use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use nozzle_harness::artifacts::{threemf_bytes, write_mesh};
use nozzle_harness::cad::compile;
use nozzle_harness::critique::IssueCode;
use nozzle_harness::events::{HarnessEvent, JobRequest, Version};
use nozzle_harness::mesh::TriMesh;
use nozzle_harness::models::Library;
use nozzle_harness::pipeline::{run_job, JobResult};
use nozzle_harness::spec::Bed;
use nozzle_harness::stop::Stop;

fn run(dir: &Path, req: JobRequest) -> (JobResult, Vec<HarnessEvent>) {
    let mut events = Vec::new();
    let req = JobRequest {
        out_dir: dir.to_string_lossy().into_owned(),
        max_attempts: if req.max_attempts == 0 { 3 } else { req.max_attempts },
        ..req
    };
    let result = run_job(req, &Stop::default(), |e| events.push(e));
    (result, events)
}

fn prompt(dir: &Path, text: &str) -> (JobResult, Vec<HarnessEvent>) {
    run(
        dir,
        JobRequest {
            prompt: text.into(),
            ..JobRequest::default()
        },
    )
}

fn follow_up(dir: &Path, base: &Version, text: &str) -> JobResult {
    run(
        dir,
        JobRequest {
            prompt: text.into(),
            base: base.spec.clone(),
            first_attempt: base.attempt + 1,
            ..JobRequest::default()
        },
    )
    .0
}

#[test]
fn events_arrive_in_order_and_files_exist() {
    let dir = tempfile::tempdir().unwrap();
    let (result, events) = prompt(dir.path(), "40x20x10 mm box with a 5mm hole");
    assert!(result.ok, "{}", result.message);
    let kinds: Vec<_> = events.iter().map(HarnessEvent::kind).collect();
    assert_eq!(
        kinds[..7],
        [
            "attempt_started",
            "spec_parsed",
            "code_generated",
            "compile_ok",
            "mesh_report",
            "vision_critique",
            "version_ready"
        ]
    );
    assert_eq!(kinds.last(), Some(&"job_finished"));
    for event in &events {
        if let HarnessEvent::ArtifactReady { path, bytes, .. } = event {
            assert_eq!(std::fs::metadata(path).unwrap().len(), *bytes);
        }
    }
}

#[test]
fn a_clean_part_is_not_revised() {
    let dir = tempfile::tempdir().unwrap();
    let (result, _) = prompt(dir.path(), "40x20x10 mm box with a 5mm hole");
    assert_eq!(result.versions.len(), 1);
    assert!(result.versions[0].critique.printable);
}

#[test]
fn a_thin_wall_gets_a_thicker_second_version() {
    let dir = tempfile::tempdir().unwrap();
    let (result, _) = prompt(dir.path(), "60x40x30 open box with 0.6mm walls");
    assert_eq!(result.versions.len(), 2);
    let [first, second] = &result.versions[..] else {
        panic!()
    };
    assert_eq!(first.critique.issues[0].code, IssueCode::ThinWall);
    assert_eq!(second.spec.as_ref().unwrap().wall, 1.2);
    assert_eq!(second.changes, vec!["Wall 0.6 → 1.2 mm"]);
    assert!(second.report.volume_mm3 > first.report.volume_mm3);
    assert!(second.critique.printable);
}

#[test]
fn a_ball_gets_a_flat_base() {
    let dir = tempfile::tempdir().unwrap();
    let (result, _) = prompt(dir.path(), "sphere 30mm");
    let last = result.versions.last().unwrap();
    assert_eq!(result.versions.len(), 2);
    assert!(last.report.bed_contact_mm2 > 100.0);
    assert!(last.critique.printable, "{:?}", last.critique.issues);
}

#[test]
fn an_oversized_part_is_turned_or_reported() {
    let dir = tempfile::tempdir().unwrap();
    let bed = Bed { x: 100.0, y: 200.0, z: 100.0 };
    let build = |text: &str| {
        run(
            dir.path(),
            JobRequest {
                prompt: text.into(),
                bed,
                ..JobRequest::default()
            },
        )
        .0
    };
    let turned = build("180x80x5 plate");
    assert_eq!(turned.versions.len(), 2);
    assert!(turned.versions[1].report.fits_bed);
    let too_big = build("300x300x5 plate");
    assert_eq!(too_big.versions.len(), 1);
    assert_eq!(too_big.versions[0].critique.issues[0].code, IssueCode::ExceedsBed);
}

#[test]
fn follow_ups_change_the_current_part() {
    let dir = tempfile::tempdir().unwrap();
    let (result, _) = prompt(dir.path(), "40x20x10 box");
    let base = &result.versions[0];
    let taller = follow_up(dir.path(), base, "make it 10mm taller");
    assert_eq!(taller.versions[0].attempt, 2);
    assert_eq!(taller.versions[0].report.bounds.size.z, 20.0);
    assert_eq!(taller.versions[0].changes, vec!["Height 10 → 20 mm"]);
    let other = follow_up(dir.path(), base, "M8 washer");
    assert!(other.versions[0].changes.is_empty());
    assert_eq!(other.versions[0].report.bounds.size.x, 16.0);
}

#[test]
fn manual_sizes_are_kept_as_entered() {
    let dir = tempfile::tempdir().unwrap();
    let (result, _) = prompt(dir.path(), "60x40x30 open box with 2mm walls");
    let base = &result.versions[0];
    let edit = |params: &[(&str, f64)], fix| {
        run(
            dir.path(),
            JobRequest {
                base: base.spec.clone(),
                params: params.iter().map(|(k, v)| (k.to_string(), *v)).collect::<BTreeMap<_, _>>(),
                fix,
                first_attempt: 2,
                max_attempts: 1,
                ..JobRequest::default()
            },
        )
        .0
    };
    let thin = edit(&[("wall", 0.8)], false);
    assert_eq!(thin.versions.len(), 1);
    assert_eq!(thin.versions[0].spec.as_ref().unwrap().wall, 0.8);
    assert!(thin.versions[0].critique.issues[0].fix.is_some());
    assert!(!edit(&[("wall", 30.0)], false).ok);
    assert!(!edit(&[], true).ok, "a clean part has nothing to fix");
}

#[test]
fn a_part_without_a_spec_can_still_be_resized() {
    let dir = tempfile::tempdir().unwrap();
    let edit = |prompt: &str, value: Option<f64>| {
        run(
            dir.path(),
            JobRequest {
                prompt: prompt.into(),
                base_source: Some("side = 20; // [5:50] Side (mm)\ncube(side);".into()),
                params: value.map(|v| ("side".to_string(), v)).into_iter().collect(),
                first_attempt: 2,
                ..JobRequest::default()
            },
        )
        .0
    };
    let bigger = edit("", Some(30.0));
    assert!(bigger.ok, "{}", bigger.message);
    assert_eq!(bigger.versions[0].changes, vec!["Side 20 → 30 mm"]);
    assert_eq!(bigger.versions[0].report.bounds.size.z, 30.0);
    assert_eq!(bigger.versions[0].params[0].value, 30.0);
    assert!(edit("", Some(80.0)).message.contains("between 5 and 50"));
    assert!(edit("make it rounder", None).message.contains("Choose an agent"));
}

#[test]
fn an_unknown_part_asks_instead_of_guessing() {
    let dir = tempfile::tempdir().unwrap();
    let (result, events) = prompt(dir.path(), "a spinning top");
    assert!(!result.ok);
    assert!(result.versions.is_empty());
    assert_eq!(events[0].kind(), "needs_input");
}

#[test]
fn an_unwritable_folder_is_reported() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let (result, _) = prompt(file.path(), "40x20x10 box");
    assert!(!result.ok);
    assert!(result.message.contains("could not be saved"));
    assert_eq!(result.versions.len(), 1);
}

#[test]
fn exported_3mf_shares_vertices_and_keeps_the_mesh() {
    let dir = tempfile::tempdir().unwrap();
    let (result, _) = prompt(dir.path(), "40x20x10 box with a 5mm hole");
    let version = &result.versions[0];
    let mesh = TriMesh::from_buffers(&version.mesh).unwrap();
    assert_eq!(mesh.report(Bed::default()).open_edges, 0);

    let path = dir.path().join("out.3mf");
    write_mesh(&path, &mesh).unwrap();
    let mut zip = zip::ZipArchive::new(File::open(&path).unwrap()).unwrap();
    let mut xml = String::new();
    zip.by_name("3D/3dmodel.model").unwrap().read_to_string(&mut xml).unwrap();
    assert_eq!(xml.matches("<vertex ").count(), version.report.vertices);
    assert_eq!(xml.matches("<triangle ").count(), version.report.triangles);

    let stl = dir.path().join("out.STL");
    let bytes = write_mesh(&stl, &mesh).unwrap();
    assert_eq!(bytes as usize, 84 + 50 * version.report.triangles);
}

#[test]
fn a_model_file_is_opened_in_the_middle_and_can_be_scaled() {
    let dir = tempfile::tempdir().unwrap();
    let source = "translate([90, 40, 7]) color(\"teal\") cube([20, 10, 5]);";
    let bytes = threemf_bytes(&compile(source).unwrap()).unwrap();
    let name = Library::new(dir.path()).add("clip.3mf", &bytes).unwrap();
    let request = JobRequest {
        data_dir: dir.path().to_string_lossy().into_owned(),
        ..JobRequest::default()
    };
    let (opened, _) = run(
        dir.path(),
        JobRequest {
            open: Some(name),
            ..request.clone()
        },
    );
    assert!(opened.ok, "{}", opened.message);
    let version = &opened.versions[0];
    let bounds = &version.report.bounds;
    assert_eq!((bounds.min.x, bounds.max.y, bounds.min.z), (-10.0, 5.0, 0.0));
    assert_eq!(version.mesh.colors[0].color.as_deref(), Some("#008080"));

    let (scaled, _) = run(
        dir.path(),
        JobRequest {
            base_source: Some(version.source.clone()),
            params: BTreeMap::from([("size".into(), 200.0)]),
            ..request
        },
    );
    assert!(scaled.ok, "{}", scaled.message);
    assert_eq!(scaled.versions[0].report.bounds.size.x, 40.0);
}

#[test]
fn a_color_can_be_changed_by_hand() {
    let dir = tempfile::tempdir().unwrap();
    let (result, _) = run(
        dir.path(),
        JobRequest {
            base_source: Some("body = \"red\"; // Body\ncolor(body) cube(10);".into()),
            colors: BTreeMap::from([("body".into(), "#00ff00".into())]),
            ..JobRequest::default()
        },
    );
    assert!(result.ok, "{}", result.message);
    let version = &result.versions[0];
    assert_eq!(version.changes, ["Body color #ff0000 → #00ff00"]);
    assert_eq!(version.colors[0].value, "#00ff00");
    assert_eq!(version.mesh.colors[0].color.as_deref(), Some("#00ff00"));
}
