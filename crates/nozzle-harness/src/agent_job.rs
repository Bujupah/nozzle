use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use base64::prelude::{Engine, BASE64_STANDARD};

use crate::acp::{AcpError, Update};
use crate::talk::Talk;
use crate::agents::{self, AgentChoice};
use crate::brief;
use crate::cad::CadError;
use crate::customize::params;
use crate::events::{Activity, HarnessEvent, Picture};
use crate::live::Live;
use crate::pipeline::{build, publish, Built, Draft, Job, Outcome};
use crate::render::{contact_sheet, motion_sheet};

/// How often a source that does not build goes back to the agent.
const MAX_CORRECTIONS: u32 = 3;
const PICTURE_PX: usize = 768;
/// Text is passed on in small batches rather than word by word.
const TEXT_INTERVAL: Duration = Duration::from_millis(80);

/// Lets an agent write the part, returns build errors to it, and has it check
/// the result until it is satisfied or `max_attempts` versions exist.
pub fn run(
    job: Job,
    choice: &AgentChoice,
    outcome: &mut Outcome,
    emit: &mut dyn FnMut(HarnessEvent),
) -> Result<(), AcpError> {
    let req = job.req;
    let data_dir = Path::new(&req.data_dir);
    let mut desk = Desk {
        name: agents::name(&choice.id, data_dir),
        attempt: req.first_attempt.max(1),
        data_dir: req.data_dir.clone(),
        emit,
    };
    desk.begin("Written by an agent");
    desk.show(Activity::Connecting);
    let cwd = agents::workspace(data_dir).map_err(|e| AcpError::Failed(e.to_string()))?;
    let session = agents::connect(choice, data_dir, &cwd, job.stop)?;
    converse(job, session, desk, outcome)
}

fn converse(
    job: Job,
    mut session: Box<dyn Talk>,
    mut desk: Desk,
    outcome: &mut Outcome,
) -> Result<(), AcpError> {
    let req = job.req;
    let name = desk.name.clone();
    if (!req.pictures.is_empty() || req.marks.iter().any(|m| m.picture.is_some())) && !session.takes_images() {
        return Err(AcpError::Failed(format!(
            "{name} can't look at pictures. Choose another agent, or describe the part in words."
        )));
    }
    let last = desk.attempt + req.max_attempts.clamp(1, 3) - 1;
    desk.show(Activity::Writing);
    let opening = opening(job, session.takes_images())?;
    let mut reply = desk.ask(job, session.as_mut(), &opening.text, &opening.pictures, outcome)?;
    let mut corrections = 0;
    loop {
        let (said, source) = brief::read_reply(&reply);
        let previous = outcome.versions.last();
        let source = source.filter(|s| previous.is_none_or(|v| v.source != *s));
        let Some(source) = source else {
            if previous.is_none() {
                if said.is_empty() {
                    return Err(AcpError::Failed(format!(
                        "{name} sent an empty reply. Its account may be out of credit. Open it in \
                         Terminal to check."
                    )));
                }
                outcome.ask(said, Vec::new(), desk.emit);
            }
            return Ok(());
        };
        if previous.is_some_and(|v| v.attempt == desk.attempt) {
            desk.attempt += 1;
            desk.begin("Corrected after a check");
        }
        if !said.is_empty() {
            (desk.emit)(HarnessEvent::AgentMessage {
                attempt: desk.attempt,
                message: said.clone(),
            });
        }
        let sizes = params(&source);
        (desk.emit)(HarnessEvent::SpecParsed {
            attempt: desk.attempt,
            summary: said.clone(),
            spec: None,
            params: sizes.clone(),
            changes: Vec::new(),
        });
        let built = match build(job, desk.attempt, &source, desk.emit) {
            Ok(built) => built,
            Err(CadError::Stopped) => return Err(AcpError::Stopped),
            Err(err) if corrections < MAX_CORRECTIONS => {
                corrections += 1;
                desk.show(Activity::Correcting);
                let message = brief::correction(&err.to_string());
                reply = desk.ask(job, session.as_mut(), &message, &[], outcome)?;
                continue;
            }
            Err(err) => {
                return Err(AcpError::Failed(match previous {
                    Some(v) => format!(
                        "{name} tried to improve version {}, but the new one did not build. {err}",
                        v.attempt
                    ),
                    None => format!("{name} could not write a part that builds. {err}"),
                }))
            }
        };
        let draft = Draft {
            attempt: desk.attempt,
            reason: "Written by an agent".into(),
            summary: said,
            spec: None,
            params: sizes,
            changes: Vec::new(),
            source,
        };
        let version = publish(req, draft, &built, outcome, desk.emit).map_err(AcpError::Failed)?;
        if desk.attempt >= last {
            return Ok(());
        }

        let pictures = if session.takes_images() { look(&built) } else { Vec::new() };
        let message = brief::review(&built, &version, !pictures.is_empty());
        desk.show(Activity::Reviewing);
        reply = desk.ask(job, session.as_mut(), &message, &pictures, outcome)?;
    }
}

struct Message {
    text: String,
    pictures: Vec<Picture>,
}

/// The first message: the request with the user's pictures, and what imported
/// models look like, which their source does not show.
fn opening(job: Job, takes_images: bool) -> Result<Message, AcpError> {
    let req = job.req;
    let mut pictures = req.pictures.clone();
    if takes_images {
        pictures.extend(req.marks.iter().filter_map(|mark| mark.picture.clone()));
    }
    let mut models = Vec::new();
    let current = req.base_source.as_deref().unwrap_or_default();
    let names = req.models.iter().map(String::as_str).chain(brief::imported_by(current));
    for name in names {
        if models.iter().any(|m: &brief::ModelNote| m.name == name) {
            continue;
        }
        let model = job.library.get(name).map_err(AcpError::Failed)?;
        let picture = png(contact_sheet(&model.mesh, PICTURE_PX)).filter(|_| takes_images);
        models.push(brief::ModelNote {
            name: name.to_string(),
            bounds: model.mesh.bounds(),
            pieces: model.mesh.piece_bounds(),
            can_be_changed: model.solid.is_some(),
            has_picture: picture.is_some(),
        });
        pictures.extend(picture);
    }
    Ok(Message {
        text: brief::request(req, &models),
        pictures,
    })
}

/// Pictures of a built part, and of its parts put together.
fn look(built: &Built) -> Vec<Picture> {
    let assembled = built.assembly.as_ref().map(|assembly| {
        if assembly.moves() {
            motion_sheet(&[0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0].map(|t| assembly.at(t)), PICTURE_PX)
        } else {
            contact_sheet(&assembly.at(0.0), PICTURE_PX)
        }
    });
    let sheets = [Some(contact_sheet(&built.mesh, PICTURE_PX)), assembled];
    sheets.into_iter().flatten().filter_map(png).collect()
}

fn png(bytes: io::Result<Vec<u8>>) -> Option<Picture> {
    bytes.ok().map(|bytes| Picture {
        mime: "image/png".into(),
        data: BASE64_STANDARD.encode(bytes),
    })
}

/// Passes what the agent does on to the app, under the version being worked on.
struct Desk<'a> {
    name: String,
    attempt: u32,
    data_dir: String,
    emit: &'a mut dyn FnMut(HarnessEvent),
}

impl Desk<'_> {
    fn begin(&mut self, reason: &str) {
        (self.emit)(HarnessEvent::AttemptStarted {
            attempt: self.attempt,
            reason: reason.into(),
        });
    }

    fn show(&mut self, activity: Activity) {
        (self.emit)(HarnessEvent::AgentActivity {
            attempt: self.attempt,
            agent: self.name.clone(),
            activity,
        });
    }

    fn ask(
        &mut self,
        job: Job,
        session: &mut dyn Talk,
        text: &str,
        pictures: &[Picture],
        outcome: &Outcome,
    ) -> Result<String, AcpError> {
        let attempt = self.attempt;
        let emit = &mut *self.emit;
        let base = outcome
            .versions
            .last()
            .map(|v| v.source.clone())
            .or_else(|| job.req.base_source.clone());
        let live = Live::start(Path::new(&self.data_dir), base);
        let (mut thinking, mut waiting) = (false, String::new());
        let mut sent = Instant::now();
        let show = |live: &Live, emit: &mut dyn FnMut(HarnessEvent)| {
            if let Some(look) = live.look() {
                emit(HarnessEvent::PartGrew {
                    attempt,
                    mesh: look.mesh.buffers(),
                    assembled: look.assembled,
                    added: look.added,
                });
            }
        };
        let reply = session.ask(text, pictures, &mut |update| {
            let (thought, chunk) = match update {
                Update::Thought(text) => (true, text),
                Update::Text(text) => {
                    live.write(&text);
                    (false, text)
                }
                Update::Refused(tool) => {
                    emit(HarnessEvent::ToolRefused { attempt, tool });
                    return;
                }
            };
            show(&live, emit);
            if (thought != thinking || sent.elapsed() > TEXT_INTERVAL) && !waiting.is_empty() {
                emit(HarnessEvent::AgentText {
                    attempt,
                    thought: thinking,
                    text: std::mem::take(&mut waiting),
                });
                sent = Instant::now();
            }
            thinking = thought;
            waiting.push_str(&chunk);
        });
        if let Some(look) = live.finish() {
            emit(HarnessEvent::PartGrew {
                attempt,
                mesh: look.mesh.buffers(),
                assembled: look.assembled,
                added: look.added,
            });
        }
        if !waiting.is_empty() {
            emit(HarnessEvent::AgentText {
                attempt,
                thought: thinking,
                text: waiting,
            });
        }
        reply.map_err(|e| match e {
            AcpError::Failed(why) => {
                AcpError::Failed(format!("{} stopped with an error: {why}", self.name))
            }
            other => other,
        })
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::acp::{Launch, Session};
    use crate::events::JobRequest;
    use crate::models::Library;
    use crate::stop::Stop;

    /// Runs a job against a shell script that speaks just enough ACP to give
    /// the prepared replies in order.
    fn talk(replies: &[&str]) -> (Result<(), AcpError>, Outcome, Vec<HarnessEvent>) {
        talk_about(JobRequest::default(), replies)
    }

    fn talk_about(
        req: JobRequest,
        replies: &[&str],
    ) -> (Result<(), AcpError>, Outcome, Vec<HarnessEvent>) {
        let dir = tempfile::tempdir().unwrap();
        let mut script = String::from(
            "read -r _; echo '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}'\n\
             read -r _; echo '{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"sessionId\":\"s\"}}'\n",
        );
        for (i, text) in replies.iter().enumerate() {
            let update = serde_json::json!({
                "jsonrpc": "2.0", "method": "session/update",
                "params": { "update": {
                    "sessionUpdate": "agent_message_chunk", "content": { "text": text },
                } },
            });
            let done = serde_json::json!({
                "jsonrpc": "2.0", "id": i + 3, "result": { "stopReason": "end_turn" },
            });
            script.push_str(&format!("read -r _\ncat <<'END'\n{update}\n{done}\nEND\n"));
        }
        let launch = Launch {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), script],
            env: Vec::new(),
            saved_login: None,
        };
        let req = JobRequest {
            out_dir: dir.path().to_string_lossy().into_owned(),
            first_attempt: 1,
            max_attempts: 3,
            ..req
        };
        let stop = Stop::default();
        let session: Box<dyn Talk> = Box::new(Session::start(&launch, dir.path(), stop.clone()).unwrap());
        let (mut outcome, mut events) = (Outcome::default(), Vec::new());
        let mut emit = |event| events.push(event);
        let desk = Desk {
            name: "Tester".into(),
            attempt: 1,
            data_dir: dir.path().to_string_lossy().into_owned(),
            emit: &mut emit,
        };
        let library = Library::new(dir.path());
        let job = Job {
            req: &req,
            library: &library,
            stop: &stop,
        };
        let done = converse(job, session, desk, &mut outcome);
        (done, outcome, events)
    }

    fn count(events: &[HarnessEvent], kind: &str) -> usize {
        events.iter().filter(|e| e.kind() == kind).count()
    }

    #[test]
    fn a_build_error_goes_back_and_an_approved_part_ends_the_job() {
        let (done, outcome, events) = talk(&[
            "A cube.\n```openscad\ncube(10;\n```",
            "A cube.\n```openscad\nside = 10; // [5:50] Side (mm)\ncube(side);\n```",
            "OK",
        ]);
        assert_eq!(done, Ok(()));
        assert_eq!(count(&events, "compile_err"), 1);
        assert_eq!(outcome.versions.len(), 1);
        assert_eq!(outcome.versions[0].summary, "A cube.");
        assert_eq!(outcome.versions[0].params[0].label, "Side");
        assert!(count(&events, "part_grew") >= 1);
    }

    #[test]
    fn a_correction_after_the_check_becomes_the_next_version() {
        let (done, outcome, _) = talk(&[
            "A cube.\n```openscad\ncube(10);\n```",
            "Now taller.\n```openscad\ncube([10, 10, 20]);\n```",
            "OK",
        ]);
        assert_eq!(done, Ok(()));
        let attempts: Vec<_> = outcome.versions.iter().map(|v| v.attempt).collect();
        assert_eq!(attempts, [1, 2]);
    }

    #[test]
    fn a_reply_without_a_part_is_a_question() {
        let (done, outcome, events) = talk(&["How wide should it be?"]);
        assert_eq!(done, Ok(()));
        assert!(outcome.versions.is_empty());
        assert_eq!(count(&events, "needs_input"), 1);
        assert!(matches!(talk(&[""]).0, Err(AcpError::Failed(_))));
    }

    #[test]
    fn an_agent_that_never_gets_it_right_is_reported() {
        let bad = "A cube.\n```openscad\ncube(10;\n```";
        let (done, outcome, _) = talk(&[bad; 4]);
        assert!(matches!(done, Err(AcpError::Failed(why)) if why.contains("Line 1")));
        assert!(outcome.versions.is_empty());
    }

    #[test]
    fn an_assembly_is_checked_and_a_broken_one_goes_back() {
        let good = "A box.\n```openscad\nmodule tray() cube(9); module lid() cube([9, 9, 1]);\n\
                    tray(); translate([0, 0, 9 + 9 * $t]) lid();\n```";
        let bad = good.replace("9 + 9", "8 + nine");
        let (done, outcome, events) = talk(&[&bad, good, "OK"]);
        assert_eq!(done, Ok(()));
        assert_eq!(count(&events, "compile_err"), 1);
        assert_eq!(count(&events, "assembly_checked"), 1);
        let assembly = outcome.versions[0].assembly.as_ref().unwrap();
        assert!(assembly.moves() && assembly.parts[1].name == "Lid");
    }

    #[test]
    fn pictures_need_an_agent_that_can_see() {
        let req = JobRequest {
            pictures: vec![Picture {
                mime: "image/png".into(),
                data: String::new(),
            }],
            ..JobRequest::default()
        };
        let (done, ..) = talk_about(req, &["OK"]);
        assert!(matches!(done, Err(AcpError::Failed(why)) if why.contains("look at pictures")));
    }
}
