use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde::{Deserialize, Serialize};

use crate::acp::{AcpError, Launch, Models, Session};
use crate::chat::{self, Chat};
use crate::clients::{self, Client};
use crate::connections::{self, Connection};
use crate::programs::{self, behind_shim, find_node, path_with, search_path};
use crate::stop::Stop;
use crate::talk::Talk;

const NO_NODE: &str = "it needs a working Node.js, which was not found";

/// Which agent writes the part, and with which of its models.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentChoice {
    pub id: String,
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AgentState {
    Ready,
    /// The agent is installed but needs its ACP adapter first.
    NeedsAdapter,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentInfo {
    pub id: String,
    pub name: String,
    pub state: AgentState,
}

/// An npm package that speaks ACP for an agent that does not do so itself.
struct Adapter {
    package: &'static str,
    version: &'static str,
    entry: &'static str,
    /// Tells the adapter to use the installed agent instead of a bundled copy.
    program_env: &'static str,
}

/// For agents that must be told to load the login they already have.
struct SavedLogin {
    method: &'static str,
    status_args: &'static [&'static str],
    signed_out: &'static str,
}

struct Known {
    id: &'static str,
    name: &'static str,
    program: &'static str,
    args: &'static [&'static str],
    /// Settings that keep the agent from using tools without asking.
    env: &'static [(&'static str, &'static str)],
    sign_in: &'static str,
    saved_login: Option<SavedLogin>,
    adapter: Option<Adapter>,
}

const KNOWN: [Known; 7] = [
    Known {
        id: "claude",
        name: "Claude Code",
        program: "claude",
        args: &[],
        env: &[],
        sign_in: "claude",
        saved_login: None,
        adapter: Some(Adapter {
            package: "@agentclientprotocol/claude-agent-acp",
            version: "0.119.2",
            entry: "dist/index.js",
            program_env: "CLAUDE_CODE_EXECUTABLE",
        }),
    },
    Known {
        id: "codex",
        name: "Codex",
        program: "codex",
        args: &[],
        env: &[],
        sign_in: "codex login",
        saved_login: None,
        adapter: Some(Adapter {
            package: "@agentclientprotocol/codex-acp",
            version: "2.17.0",
            entry: "dist/index.js",
            program_env: "CODEX_PATH",
        }),
    },
    Known {
        id: "cursor",
        name: "Cursor",
        program: "cursor-agent",
        args: &["acp"],
        env: &[],
        sign_in: "cursor-agent login",
        saved_login: Some(SavedLogin {
            method: "cursor_login",
            status_args: &["status"],
            signed_out: "Not logged in",
        }),
        adapter: None,
    },
    Known {
        id: "kimi",
        name: "Kimi",
        program: "kimi",
        args: &["acp"],
        env: &[],
        sign_in: "kimi login",
        saved_login: None,
        adapter: None,
    },
    Known {
        id: "gemini",
        name: "Gemini CLI",
        program: "gemini",
        args: &["--acp"],
        env: &[],
        sign_in: "gemini",
        saved_login: None,
        adapter: None,
    },
    Known {
        id: "copilot",
        name: "GitHub Copilot",
        program: "copilot",
        args: &["--acp"],
        env: &[],
        sign_in: "copilot login",
        saved_login: None,
        adapter: None,
    },
    Known {
        id: "goose",
        name: "Goose",
        program: "goose",
        args: &["acp"],
        env: &[("GOOSE_MODE", "chat")],
        sign_in: "goose configure",
        saved_login: None,
        adapter: None,
    },
];

/// Agents installed on this computer, then the model services the user added.
/// `data_dir` is where adapters and connections are kept.
pub fn installed(data_dir: &Path) -> Vec<AgentInfo> {
    let mut agents: Vec<AgentInfo> = KNOWN
        .iter()
        .filter(|known| programs::find(known.program).is_some())
        .map(|known| AgentInfo {
            id: known.id.into(),
            name: known.name.into(),
            state: match &known.adapter {
                Some(adapter) if !adapter_entry(data_dir, known, adapter).is_file() => {
                    AgentState::NeedsAdapter
                }
                _ => AgentState::Ready,
            },
        })
        .collect();
    agents.extend(connections::load(data_dir).connections.into_iter().filter(connections::ready).map(
        |connection| AgentInfo {
            id: connection.id,
            name: connection.name,
            state: AgentState::Ready,
        },
    ));
    agents.extend(clients::list(data_dir).into_iter().map(|client| AgentInfo {
        id: client.id,
        name: client.name,
        state: AgentState::Ready,
    }));
    agents
}

pub fn name(id: &str, data_dir: &Path) -> String {
    if let Some(known) = KNOWN.iter().find(|k| k.id == id) {
        return known.name.into();
    }
    if let Some(client) = clients::get(data_dir, id) {
        return client.name;
    }
    connections::get(data_dir, id).map(|c| c.name).unwrap_or_else(|| id.into())
}

/// Starts an agent and opens a session with it.
pub fn connect(
    choice: &AgentChoice,
    data_dir: &Path,
    cwd: &Path,
    stop: &Stop,
) -> Result<Box<dyn Talk>, AcpError> {
    if let Some(connection) = connections::get(data_dir, &choice.id) {
        return open_chat(connection, choice.model.clone(), stop).map(|chat| Box::new(chat) as Box<dyn Talk>);
    }
    if let Some(client) = clients::get(data_dir, &choice.id) {
        return open_client(&client, choice.model.clone(), cwd, stop);
    }
    let known = known(&choice.id).map_err(AcpError::Failed)?;
    let explain = |e: AcpError| match e {
        AcpError::Stopped => AcpError::Stopped,
        AcpError::SignIn(_) => AcpError::SignIn(format!(
            "{} is not signed in. Run “{}” in a terminal, then try again.",
            known.name, known.sign_in
        )),
        AcpError::Failed(why) => AcpError::Failed(format!("{} did not start: {why}.", known.name)),
    };
    let launch = launch(known, data_dir).map_err(explain)?;
    let mut session = Session::start(&launch, cwd, stop.clone()).map_err(explain)?;
    if let Some(model) = &choice.model {
        session.set_model(model).map_err(explain)?;
    }
    Ok(Box::new(session))
}

fn open_chat(connection: Connection, model: Option<String>, stop: &Stop) -> Result<Chat, AcpError> {
    Chat::open(connection, model, stop.clone())
}

fn open_client(
    client: &Client,
    model: Option<String>,
    cwd: &Path,
    stop: &Stop,
) -> Result<Box<dyn Talk>, AcpError> {
    let explain = |e: AcpError| match e {
        AcpError::Stopped => AcpError::Stopped,
        AcpError::SignIn(detail) => AcpError::SignIn(format!(
            "{} needs you to sign in. Sign in with its CLI in a terminal, then try again. {detail}",
            client.name
        )),
        AcpError::Failed(why) => AcpError::Failed(format!("{} did not start: {why}.", client.name)),
    };
    let launch = clients::launch(client).map_err(explain)?;
    let mut session = Session::start(&launch, cwd, stop.clone()).map_err(explain)?;
    if let Some(model) = &model {
        session.set_model(model).map_err(explain)?;
    }
    Ok(Box::new(session))
}

/// Asks an agent which models it offers. This does not send it a prompt.
pub fn models(id: &str, data_dir: &Path) -> Result<Models, AcpError> {
    if let Some(connection) = connections::get(data_dir, id) {
        let key = crate::keys::load(&connection.id).map_err(AcpError::Failed)?;
        return chat::list_models(&connection, key.as_deref(), &Stop::default());
    }
    let cwd = workspace(data_dir).map_err(|e| AcpError::Failed(e.to_string()))?;
    if let Some(client) = clients::get(data_dir, id) {
        let launch = clients::launch(&client)?;
        return Session::start(&launch, &cwd, Stop::default()).map(|session| session.models.clone());
    }
    let known = known(id).map_err(AcpError::Failed)?;
    let launch = launch(known, data_dir)?;
    Session::start(&launch, &cwd, Stop::default()).map(|session| session.models.clone())
}

/// An empty folder, so agents have no project files to look at.
pub fn workspace(data_dir: &Path) -> std::io::Result<PathBuf> {
    let dir = data_dir.join("agents").join("workspace");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Downloads the adapter an agent needs into Nozzle's own data folder.
pub fn install_adapter(id: &str, data_dir: &Path) -> Result<(), String> {
    let known = known(id)?;
    let Some(adapter) = &known.adapter else {
        return Ok(());
    };
    let node = find_node().ok_or_else(|| format!("{} cannot be set up: {NO_NODE}.", known.name))?;
    // Safe-chain scans packages for malware. Use it wherever its owner set it up.
    let npm = programs::find("aikido-npm")
        .or_else(|| programs::find("npm"))
        .ok_or_else(|| format!("{} needs npm, which was not found.", known.name))?;
    let dir = adapter_dir(data_dir, known);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    fs::write(dir.join("package.json"), "{ \"private\": true }\n").map_err(|e| e.to_string())?;
    let output = programs::command(npm)
        .args(["install", "--omit=optional", "--ignore-scripts", "--no-audit", "--no-fund"])
        .arg(format!("{}@{}", adapter.package, adapter.version))
        .current_dir(&dir)
        .env("PATH", path_with(&node))
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("npm could not start: {e}"))?;
    if output.status.success() && adapter_entry(data_dir, known, adapter).is_file() {
        return Ok(());
    }
    let _ = fs::remove_dir_all(&dir);
    let errors = String::from_utf8_lossy(&output.stderr);
    let last = errors.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("unknown error");
    Err(format!("The {} adapter could not be downloaded: {}", known.name, last.trim()))
}

fn known(id: &str) -> Result<&'static Known, String> {
    KNOWN.iter().find(|k| k.id == id).ok_or_else(|| format!("there is no agent called “{id}”"))
}

fn launch(known: &Known, data_dir: &Path) -> Result<Launch, AcpError> {
    let program = programs::find(known.program)
        .ok_or_else(|| AcpError::Failed("it is no longer installed".into()))?;
    if let Some(login) = &known.saved_login {
        if is_signed_out(&program, login) {
            return Err(AcpError::SignIn(login.signed_out.into()));
        }
    }
    let saved_login = known.saved_login.as_ref().map(|login| login.method.to_string());
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let mut env: Vec<(String, String)> =
        known.env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let Some(adapter) = &known.adapter else {
        env.push(("PATH".into(), search_path().into()));
        return Ok(Launch {
            program: text(&program),
            args: known.args.iter().map(|a| a.to_string()).collect(),
            env,
            saved_login,
        });
    };
    let entry = adapter_entry(data_dir, known, adapter);
    if !entry.is_file() {
        return Err(AcpError::Failed("its adapter is not set up yet".into()));
    }
    let node = find_node().ok_or_else(|| AcpError::Failed(NO_NODE.into()))?;
    env.push(("PATH".into(), path_with(&node)));
    env.push((adapter.program_env.into(), text(&behind_shim(&program))));
    Ok(Launch {
        program: text(&node),
        args: vec![text(&entry)],
        env,
        saved_login,
    })
}

fn is_signed_out(program: &Path, login: &SavedLogin) -> bool {
    let status = programs::command(program)
        .args(login.status_args)
        .env("PATH", search_path())
        .stdin(Stdio::null())
        .output();
    // When the state is unknown, starting a login unasked would be the worse mistake.
    status.map_or(true, |out| {
        !out.status.success() || String::from_utf8_lossy(&out.stdout).contains(login.signed_out)
    })
}

fn adapter_dir(data_dir: &Path, known: &Known) -> PathBuf {
    data_dir.join("agents").join(known.id)
}

fn adapter_entry(data_dir: &Path, known: &Known, adapter: &Adapter) -> PathBuf {
    adapter_dir(data_dir, known)
        .join("node_modules")
        .join(adapter.package)
        .join(adapter.entry)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_adapter_must_be_installed_before_its_agent_is_ready() {
        let dir = tempfile::tempdir().unwrap();
        let claude = known("claude").unwrap();
        let adapter = claude.adapter.as_ref().unwrap();
        let entry = adapter_entry(dir.path(), claude, adapter);
        assert!(!entry.is_file());
        assert!(entry.starts_with(dir.path()));
    }

    #[test]
    fn unknown_agents_are_an_error() {
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(models("nobody", dir.path()), Err(AcpError::Failed(_))));
    }
}
