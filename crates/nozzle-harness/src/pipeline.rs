use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

use base64::prelude::{Engine, BASE64_STANDARD};
use serde::{Deserialize, Serialize};

use crate::acp::AcpError;
use crate::agent_job;
use crate::artifacts::{write_bytes, write_json, write_mesh};
use crate::cad::{assemble, compile, compile_with, has_assembly, Assembly, CadError, Scene};
use crate::critique::{critique, plan_fix};
use crate::customize;
use crate::events::{HarnessEvent, JobRequest, Version};
use crate::mesh::TriMesh;
use crate::models::Library;
use crate::parse::{edit_spec, parse_prompt, starts_new_part, NeedsInput};
use crate::render::thumbnail;
use crate::scad::generate_source;
use crate::spec::{fmt, Param, Spec};
use crate::stop::Stop;

const THUMBNAIL_PX: usize = 160;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobResult {
    pub ok: bool,
    pub stopped: bool,
    pub message: String,
    pub versions: Vec<Version>,
}

/// What every step of a job works with.
#[derive(Clone, Copy)]
pub struct Job<'a> {
    pub req: &'a JobRequest,
    pub library: &'a Library,
    pub stop: &'a Stop,
}

/// What a job has produced so far.
#[derive(Default)]
pub struct Outcome {
    pub versions: Vec<Version>,
    question: Option<String>,
}

impl Outcome {
    /// Ends the job with a question for the user instead of a part.
    pub fn ask(
        &mut self,
        message: String,
        suggestions: Vec<String>,
        emit: &mut dyn FnMut(HarnessEvent),
    ) {
        emit(HarnessEvent::NeedsInput {
            message: message.clone(),
            suggestions,
        });
        self.question = Some(message);
    }
}

/// A part whose source is known but which has not been measured yet.
pub struct Draft {
    pub attempt: u32,
    pub reason: String,
    pub summary: String,
    pub spec: Option<Spec>,
    pub params: Vec<Param>,
    pub changes: Vec<String>,
    pub source: String,
}

/// The geometry made from a source.
pub struct Built {
    pub mesh: TriMesh,
    pub assembly: Option<Assembly>,
}

/// Builds the requested part, with an agent when one is chosen and with the
/// built-in rules otherwise. Size changes never need the agent.
pub fn run_job(req: JobRequest, stop: &Stop, mut emit: impl FnMut(HarnessEvent)) -> JobResult {
    let mut outcome = Outcome::default();
    let library = Library::new(Path::new(&req.data_dir));
    let job = Job {
        req: &req,
        library: &library,
        stop,
    };
    let by_hand = !req.params.is_empty() || !req.colors.is_empty();
    let done = match (&req.open, &req.agent, &req.base_source) {
        (Some(name), ..) => open_model(job, name, &mut outcome, &mut emit),
        (None, _, Some(source)) if by_hand && req.base.is_none() => {
            adjust(job, source, &mut outcome, &mut emit)
        }
        (None, Some(choice), _) if !by_hand && !req.fix => {
            agent_job::run(job, choice, &mut outcome, &mut emit)
        }
        _ => run_rules(job, &mut outcome, &mut emit),
    };

    let Outcome { versions, question } = outcome;
    let summary = versions.last().map(|v| v.summary.clone()).unwrap_or_default();
    let (ok, stopped, message) = match (done, question) {
        (Err(AcpError::Stopped), _) => (false, true, "Stopped".to_string()),
        (Err(AcpError::SignIn(why) | AcpError::Failed(why)), _) => (false, false, why),
        (Ok(()), Some(question)) => (false, false, question),
        (Ok(()), None) => (true, false, summary),
    };
    emit(HarnessEvent::JobFinished {
        attempts: versions.len() as u32,
        ok,
        stopped,
        message: message.clone(),
    });
    JobResult {
        ok,
        stopped,
        message,
        versions,
    }
}

/// Builds from a sentence with fixed rules. When a print check fails and a fix is
/// known, the fix becomes the next version, up to `max_attempts`.
fn run_rules(
    job: Job,
    outcome: &mut Outcome,
    emit: &mut dyn FnMut(HarnessEvent),
) -> Result<(), AcpError> {
    let req = job.req;
    let first = req.first_attempt.max(1);
    let last = first + req.max_attempts.clamp(1, 3) - 1;
    let start = match starting_point(req) {
        Ok(start) => start,
        Err(need) => {
            outcome.ask(need.message, need.suggestions, emit);
            return Ok(());
        }
    };
    let (mut spec, mut reason, mut previous) = (start.spec, start.reason, start.base);

    for attempt in first..=last {
        emit(HarnessEvent::AttemptStarted {
            attempt,
            reason: reason.clone(),
        });
        let changes = previous.as_ref().map(|b| spec.changes_from(b)).unwrap_or_default();
        emit(HarnessEvent::SpecParsed {
            attempt,
            summary: spec.describe(),
            spec: Some(spec.clone()),
            params: spec.params(),
            changes: changes.clone(),
        });
        let source = generate_source(&spec);
        let built = build(job, attempt, &source, emit).map_err(from_build)?;
        let draft = Draft {
            attempt,
            reason,
            summary: spec.describe(),
            spec: Some(spec.clone()),
            params: spec.params(),
            changes,
            source,
        };
        let version = publish(req, draft, &built, outcome, emit).map_err(AcpError::Failed)?;
        match plan_fix(&spec, &version.critique, &version.report, req.bed) {
            Some((next, why)) if attempt < last => {
                previous = Some(spec);
                spec = next;
                reason = why;
            }
            _ => break,
        }
    }
    Ok(())
}

/// Changes sizes and colours directly in a source that no spec describes.
fn adjust(
    job: Job,
    source: &str,
    outcome: &mut Outcome,
    emit: &mut dyn FnMut(HarnessEvent),
) -> Result<(), AcpError> {
    let req = job.req;
    let (source, changes) = match adjusted(req, source) {
        Ok(done) => done,
        Err(message) => {
            outcome.ask(message, Vec::new(), emit);
            return Ok(());
        }
    };
    let attempt = req.first_attempt.max(1);
    let reason = "Changed by hand".to_string();
    emit(HarnessEvent::AttemptStarted {
        attempt,
        reason: reason.clone(),
    });
    let built = build(job, attempt, &source, emit).map_err(from_build)?;
    let draft = Draft {
        attempt,
        reason,
        summary: changes.join(", "),
        spec: None,
        params: customize::params(&source),
        changes,
        source,
    };
    publish(req, draft, &built, outcome, emit).map(|_| ()).map_err(AcpError::Failed)
}

fn adjusted(req: &JobRequest, source: &str) -> Result<(String, Vec<String>), String> {
    let (sizes, colors) = (customize::params(source), customize::colors(source));
    let mut source = source.to_string();
    let mut changes = Vec::new();
    for (key, value) in &req.params {
        source = customize::set_param(&source, key, *value)?;
        if let Some(param) = sizes.iter().find(|p| p.key == *key) {
            let change = format!("{} {} → {}", param.label, fmt(param.value), fmt(*value));
            changes.push(format!("{change} {}", param.unit).trim_end().to_string());
        }
    }
    for (key, value) in &req.colors {
        source = customize::set_color(&source, key, value)?;
        if let Some(color) = colors.iter().find(|c| c.key == *key) {
            changes.push(format!("{} color {} → {value}", color.label, color.value));
        }
    }
    Ok((source, changes))
}

/// Puts a model file on the plate as the first version of a part.
fn open_model(
    job: Job,
    name: &str,
    outcome: &mut Outcome,
    emit: &mut dyn FnMut(HarnessEvent),
) -> Result<(), AcpError> {
    let attempt = job.req.first_attempt.max(1);
    let reason = "Opened from a file".to_string();
    emit(HarnessEvent::AttemptStarted {
        attempt,
        reason: reason.clone(),
    });
    let model = job.library.get(name).map_err(AcpError::Failed)?;
    let source = import_source(name, &model.mesh);
    let mut summary = format!("Opened {name}.");
    let built = if model.solid.is_some() {
        match model.closed_holes {
            0 => {}
            1 => summary.push_str(" I closed a hole in its surface."),
            n => summary.push_str(&format!(" I closed {n} holes in its surface.")),
        }
        build(job, attempt, &source, emit).map_err(from_build)?
    } else {
        summary.push_str(
            " Its surface has gaps that I could not close, so it can be viewed and saved but not \
             changed.",
        );
        let mut mesh = model.mesh.clone();
        mesh.ground_to_bed();
        Built {
            mesh,
            assembly: None,
        }
    };
    let draft = Draft {
        attempt,
        reason,
        summary,
        spec: None,
        params: if model.solid.is_some() { customize::params(&source) } else { Vec::new() },
        changes: Vec::new(),
        source,
    };
    publish(job.req, draft, &built, outcome, emit).map(|_| ()).map_err(AcpError::Failed)
}

/// Places the model in the middle of the plate and lets the user scale it.
fn import_source(name: &str, mesh: &TriMesh) -> String {
    let bounds = mesh.bounds();
    let middle = |low: f64, high: f64| fmt(-(low + high) / 2.0);
    format!(
        "size = 100; // [10:1000] Scale (%)\nscale(size / 100)\n  translate([{}, {}, {}])\n    \
         import(\"{name}\");\n",
        middle(bounds.min.x, bounds.max.x),
        middle(bounds.min.y, bounds.max.y),
        fmt(-bounds.min.z),
    )
}

fn from_build(err: CadError) -> AcpError {
    match err {
        CadError::Stopped => AcpError::Stopped,
        other => AcpError::Failed(other.to_string()),
    }
}

/// Compiles a source, puts its parts together when it says how, and reports how that went.
pub fn build(
    job: Job,
    attempt: u32,
    source: &str,
    emit: &mut dyn FnMut(HarnessEvent),
) -> Result<Built, CadError> {
    emit(HarnessEvent::CodeGenerated {
        attempt,
        language: "openscad".into(),
        source: source.into(),
    });
    let started = Instant::now();
    let built = compile_with(source, &Scene::new(job.library), job.stop).and_then(|mesh| {
        emit(HarnessEvent::CompileOk {
            attempt,
            triangles: mesh.triangles.len(),
            millis: started.elapsed().as_millis() as u64,
        });
        let assembly = has_assembly(source)
            .then(|| assemble(source, job.library, job.stop))
            .transpose()
            .map_err(|e| e.within("The assembled view did not build."))?;
        if let Some(assembly) = &assembly {
            emit(HarnessEvent::AssemblyChecked {
                attempt,
                parts: assembly.parts.iter().map(|p| p.name.clone()).collect(),
                moves: assembly.moves(),
                clashes: assembly.describe_clashes(),
            });
        }
        Ok(Built { mesh, assembly })
    });
    match &built {
        Ok(_) | Err(CadError::Stopped) => {}
        Err(err) => emit(HarnessEvent::CompileErr {
            attempt,
            message: err.to_string(),
        }),
    }
    built
}

/// Measures and checks a built part, shows it, and saves its files.
pub fn publish(
    req: &JobRequest,
    draft: Draft,
    built: &Built,
    outcome: &mut Outcome,
    emit: &mut dyn FnMut(HarnessEvent),
) -> Result<Version, String> {
    let (attempt, mesh) = (draft.attempt, &built.mesh);
    let report = mesh.report(req.bed);
    emit(HarnessEvent::MeshReport {
        attempt,
        report: report.clone(),
    });
    let review = critique(draft.spec.as_ref(), &report, req.bed);
    emit(HarnessEvent::VisionCritique {
        attempt,
        critique: review.clone(),
    });

    let picture = thumbnail(mesh, THUMBNAIL_PX).unwrap_or_default();
    let version = Version {
        attempt,
        reason: draft.reason,
        summary: draft.summary,
        spec: draft.spec,
        params: draft.params,
        colors: customize::colors(&draft.source),
        changes: draft.changes,
        source: draft.source,
        report,
        critique: review,
        thumbnail: BASE64_STANDARD.encode(&picture),
        mesh: mesh.buffers(),
        assembly: built.assembly.clone(),
    };
    emit(HarnessEvent::VersionReady {
        version: Box::new(version.clone()),
    });
    outcome.versions.push(version.clone());

    let dir = PathBuf::from(&req.out_dir).join(format!("v{attempt}"));
    let mut saved = |kind: &str, name: &str, write: &dyn Fn(&Path) -> io::Result<u64>| {
        let path = dir.join(name);
        let bytes = write(&path)?;
        emit(HarnessEvent::ArtifactReady {
            attempt,
            kind: kind.into(),
            path: path.to_string_lossy().into_owned(),
            bytes,
        });
        io::Result::Ok(())
    };
    fs::create_dir_all(&dir)
        .and_then(|()| saved("3mf", "part.3mf", &|p| write_mesh(p, mesh)))
        .and_then(|()| saved("stl", "part.stl", &|p| write_mesh(p, mesh)))
        .and_then(|()| saved("scad", "part.scad", &|p| write_bytes(p, version.source.as_bytes())))
        .and_then(|()| match &version.spec {
            Some(spec) => saved("spec", "spec.json", &|p| write_json(p, spec)),
            None => Ok(()),
        })
        .and_then(|()| {
            saved("report", "report.json", &|p| {
                write_json(p, &(&version.report, &version.critique))
            })
        })
        .and_then(|()| saved("picture", "preview.png", &|p| write_bytes(p, &picture)))
        .map_err(|e| format!("The part was built, but its files could not be saved: {e}"))?;
    Ok(version)
}

struct Start {
    spec: Spec,
    reason: String,
    base: Option<Spec>,
}

fn starting_point(req: &JobRequest) -> Result<Start, NeedsInput> {
    let Some(base) = &req.base else {
        let spec = parse_prompt(&req.prompt).map_err(|need| match req.base_source {
            Some(_) => NeedsInput::new(
                "The built-in rules can't change this part. Choose an agent below, or use the \
                 settings on the right.",
            ),
            None => need,
        })?;
        return Ok(Start {
            spec,
            reason: "First version".into(),
            base: None,
        });
    };
    if req.fix {
        let mesh = compile(&generate_source(base)).map_err(|e| NeedsInput::new(e.to_string()))?;
        let report = mesh.report(req.bed);
        let review = critique(Some(base), &report, req.bed);
        let (spec, reason) = plan_fix(base, &review, &report, req.bed)
            .ok_or_else(|| NeedsInput::new("There is no automatic fix for this part."))?;
        return Ok(Start {
            spec,
            reason,
            base: Some(base.clone()),
        });
    }
    if !req.params.is_empty() {
        let mut spec = base.clone();
        spec.assumptions.clear();
        spec.ignored.clear();
        for (key, value) in &req.params {
            spec.set_param(key, *value).map_err(NeedsInput::new)?;
        }
        if let Some(problem) = spec.problem() {
            return Err(NeedsInput::new(problem));
        }
        return Ok(Start {
            spec,
            reason: "Size changed by hand".into(),
            base: Some(base.clone()),
        });
    }
    if starts_new_part(&req.prompt, base) {
        return Ok(Start {
            spec: parse_prompt(&req.prompt)?,
            reason: "New part".into(),
            base: None,
        });
    }
    Ok(Start {
        spec: edit_spec(base, &req.prompt)?,
        reason: "Requested change".into(),
        base: Some(base.clone()),
    })
}
