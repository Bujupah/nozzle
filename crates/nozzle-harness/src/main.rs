use std::env;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::thread;

use nozzle_harness::agents::{self, AgentChoice};
use nozzle_harness::clients::{self, ClientDraft};
use nozzle_harness::connections::{self, ConnectionDraft};
use nozzle_harness::events::{HarnessEvent, JobRequest};
use nozzle_harness::mesh::MeshBuffers;
use nozzle_harness::models::Library;
use nozzle_harness::pipeline::run_job;
use nozzle_harness::spec::Bed;
use nozzle_harness::stop::Stop;
use serde::Serialize;

const USAGE: &str = "\
nozzle-harness --prompt <text> [--out dir] [--bed XxYxZ] [--attempts 1-3] [--mesh]
               [--agent id [--model id]] [--data dir]
nozzle-harness --request        read a JSON job request from the first line of standard
                                input; a later line that says stop ends the job
nozzle-harness --agents         list the agents installed on this computer
nozzle-harness --models <id>    list the models an agent offers
nozzle-harness --set-up <id>    download the adapter an agent needs
nozzle-harness --keep <file>    copy a 3MF or STL file to where parts can import it
nozzle-harness --open <file>    build a part from such a file
nozzle-harness --connections    list the model services that were added
nozzle-harness --presets        list the known model services
nozzle-harness --save-connection  read one JSON connection from standard input
nozzle-harness --forget-connection <id>
nozzle-harness --clients        list the ACP clients that were added
nozzle-harness --save-client    read one JSON ACP client from standard input, and save it only if it answers
nozzle-harness --forget-client <id>
nozzle-harness --checks         show how many versions a model may write
nozzle-harness --set-checks <1-3>

Prints one JSON event per line. Mesh data is left out unless --mesh or --request is used.";

enum Task {
    Build,
    ListAgents,
    ListModels(String),
    SetUp(String),
    Keep(PathBuf),
    Open(PathBuf),
    Connections,
    Presets,
    SaveConnection,
    Forget(String),
    Clients,
    SaveClient,
    ForgetClient(String),
    Checks,
    SetChecks(u32),
}

fn main() -> ExitCode {
    let mut req = JobRequest {
        out_dir: "artifacts".into(),
        data_dir: env::temp_dir().join("nozzle").to_string_lossy().into_owned(),
        max_attempts: 3,
        ..JobRequest::default()
    };
    let stop = Stop::default();
    let mut task = Task::Build;
    let mut include_mesh = false;
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        let outcome = match arg.as_str() {
            "--prompt" | "-p" => value(&mut args, &arg).map(|v| req.prompt = v),
            "--out" | "-o" => value(&mut args, &arg).map(|v| req.out_dir = v),
            "--data" => value(&mut args, &arg).map(|v| req.data_dir = v),
            "--bed" => value(&mut args, &arg).and_then(|v| {
                req.bed = parse_bed(&v).ok_or(format!("--bed expects XxYxZ, got {v}"))?;
                Ok(())
            }),
            "--attempts" => value(&mut args, &arg).and_then(|v| {
                req.max_attempts =
                    v.parse().map_err(|_| format!("--attempts expects a number, got {v}"))?;
                Ok(())
            }),
            "--agent" => value(&mut args, &arg).map(|id| {
                req.agent = Some(AgentChoice { id, model: None });
            }),
            "--model" => value(&mut args, &arg).and_then(|v| {
                let agent = req.agent.as_mut().ok_or("--model must come after --agent")?;
                agent.model = Some(v);
                Ok(())
            }),
            "--agents" => {
                task = Task::ListAgents;
                Ok(())
            }
            "--models" => value(&mut args, &arg).map(|id| task = Task::ListModels(id)),
            "--set-up" => value(&mut args, &arg).map(|id| task = Task::SetUp(id)),
            "--keep" => value(&mut args, &arg).map(|path| task = Task::Keep(path.into())),
            "--open" => value(&mut args, &arg).map(|path| task = Task::Open(path.into())),
            "--connections" => {
                task = Task::Connections;
                Ok(())
            }
            "--presets" => {
                task = Task::Presets;
                Ok(())
            }
            "--save-connection" => {
                task = Task::SaveConnection;
                Ok(())
            }
            "--forget-connection" => value(&mut args, &arg).map(|id| task = Task::Forget(id)),
            "--clients" => {
                task = Task::Clients;
                Ok(())
            }
            "--save-client" => {
                task = Task::SaveClient;
                Ok(())
            }
            "--forget-client" => value(&mut args, &arg).map(|id| task = Task::ForgetClient(id)),
            "--checks" => {
                task = Task::Checks;
                Ok(())
            }
            "--set-checks" => value(&mut args, &arg).and_then(|v| {
                task = Task::SetChecks(
                    v.parse().map_err(|_| format!("--set-checks expects a number, got {v}"))?,
                );
                Ok(())
            }),
            "--mesh" => {
                include_mesh = true;
                Ok(())
            }
            "--request" => {
                include_mesh = true;
                read_request(&stop).map(|r| req = r)
            }
            "--help" | "-h" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            other => Err(format!("unknown argument: {other}")),
        };
        if let Err(message) = outcome {
            eprintln!("{message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    }

    let data_dir = PathBuf::from(&req.data_dir);
    match task {
        Task::Build => build(req, &stop, include_mesh),
        Task::ListAgents => print(Ok(agents::installed(&data_dir))),
        Task::ListModels(id) => {
            print(agents::models(&id, &data_dir).map_err(|e| e.to_string()))
        }
        Task::Keep(path) => print(keep(&path, &data_dir)),
        Task::Open(path) => match keep(&path, &data_dir) {
            Ok(name) => {
                req.open = Some(name);
                build(req, &stop, include_mesh)
            }
            Err(message) => print(Err::<(), _>(message)),
        },
        Task::SetUp(id) => print(agents::install_adapter(&id, &data_dir)),
        Task::Connections => print(Ok(connections::list(&data_dir))),
        Task::Presets => print(Ok(connections::PRESETS)),
        Task::SaveConnection => print(save_connection(&data_dir)),
        Task::Forget(id) => print(connections::remove(&data_dir, &id)),
        Task::Clients => print(Ok(clients::list(&data_dir))),
        Task::SaveClient => print(save_client(&data_dir)),
        Task::ForgetClient(id) => print(clients::remove(&data_dir, &id)),
        Task::Checks => print(Ok(connections::load(&data_dir).checks)),
        Task::SetChecks(checks) => print(connections::set_checks(&data_dir, checks).map(|s| s.checks)),
    }
}

fn save_connection(data_dir: &Path) -> Result<connections::ConnectionInfo, String> {
    let mut line = String::new();
    io::stdin().read_line(&mut line).map_err(|e| e.to_string())?;
    let draft: ConnectionDraft = serde_json::from_str(&line).map_err(|e| format!("bad connection: {e}"))?;
    connections::put(data_dir, draft)
}

fn save_client(data_dir: &Path) -> Result<clients::CheckedClient, String> {
    let mut line = String::new();
    io::stdin().read_line(&mut line).map_err(|e| e.to_string())?;
    let draft: ClientDraft = serde_json::from_str(&line).map_err(|e| format!("bad ACP client: {e}"))?;
    clients::add(data_dir, draft)
}

fn keep(path: &Path, data_dir: &Path) -> Result<String, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let bytes = fs::read(path).map_err(|e| format!("{} could not be read: {e}", path.display()))?;
    Library::new(data_dir).add(&name, &bytes)
}

fn build(req: JobRequest, stop: &Stop, include_mesh: bool) -> ExitCode {
    let result = run_job(req, stop, |mut event| {
        match &mut event {
            HarnessEvent::VersionReady { version } if !include_mesh => {
                version.mesh = MeshBuffers::default();
                version.assembly = None;
                version.thumbnail.clear();
            }
            HarnessEvent::PartGrew { mesh, .. } if !include_mesh => *mesh = MeshBuffers::default(),
            _ => {}
        }
        print_line(&event);
    });
    if result.ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn print(result: Result<impl Serialize, String>) -> ExitCode {
    match result {
        Ok(value) => {
            print_line(&value);
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(1)
        }
    }
}

fn print_line(value: &impl Serialize) {
    let line = serde_json::to_string(value).unwrap_or_default();
    let mut stdout = io::stdout();
    let _ = writeln!(stdout, "{line}");
    let _ = stdout.flush();
}

fn value(args: &mut impl Iterator<Item = String>, name: &str) -> Result<String, String> {
    args.next().ok_or_else(|| format!("{name} needs a value"))
}

fn read_request(stop: &Stop) -> Result<JobRequest, String> {
    let mut line = String::new();
    io::stdin().read_line(&mut line).map_err(|e| e.to_string())?;
    let stop = stop.clone();
    thread::spawn(move || {
        if io::stdin().lock().lines().map_while(Result::ok).any(|l| l.trim() == "stop") {
            stop.set();
        }
    });
    serde_json::from_str(&line).map_err(|e| format!("bad request: {e}"))
}

fn parse_bed(text: &str) -> Option<Bed> {
    let parts: Vec<f64> = text
        .split(['x', 'X', '×'])
        .map(|p| p.trim().parse().ok())
        .collect::<Option<_>>()?;
    match parts[..] {
        [x, y, z] => Some(Bed { x, y, z }),
        _ => None,
    }
}
