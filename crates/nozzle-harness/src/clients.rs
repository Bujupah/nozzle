use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::acp::{AcpError, Launch, Models, Session};
use crate::agents;
use crate::programs::{self, search_path};
use crate::stop::Stop;

/// An ACP agent the user added by giving the command that starts it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Client {
    pub id: String,
    pub name: String,
    pub command: String,
}

/// What the settings window sends when an ACP client is added.
#[derive(Debug, Clone, Deserialize)]
pub struct ClientDraft {
    pub name: String,
    pub command: String,
}

/// A saved client, and the models it offered when it was checked.
#[derive(Debug, Clone, Serialize)]
pub struct CheckedClient {
    pub id: String,
    pub name: String,
    pub command: String,
    pub models: Models,
}

pub fn load(data_dir: &Path) -> Vec<Client> {
    fs::read_to_string(path(data_dir))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn list(data_dir: &Path) -> Vec<Client> {
    load(data_dir)
}

pub fn get(data_dir: &Path, id: &str) -> Option<Client> {
    load(data_dir).into_iter().find(|client| client.id == id)
}

/// Starts the command, asks which models it offers, and saves it only if that works.
pub fn add(data_dir: &Path, draft: ClientDraft) -> Result<CheckedClient, String> {
    let command = draft.command.trim();
    let words = split_command(command)?;
    let name = draft.name.trim();
    let name = if name.is_empty() { words[0].clone() } else { name.to_string() };
    let models = probe(command, data_dir).map_err(|why| explain(command, why))?;
    let client = Client { id: fresh_id(), name, command: command.to_string() };
    let mut clients = load(data_dir);
    clients.push(client.clone());
    save(data_dir, &clients)?;
    Ok(CheckedClient {
        id: client.id,
        name: client.name,
        command: client.command,
        models,
    })
}

pub fn remove(data_dir: &Path, id: &str) -> Result<(), String> {
    let mut clients = load(data_dir);
    clients.retain(|client| client.id != id);
    save(data_dir, &clients)
}

/// How to start a saved client. The command is split again so a later edit of the file cannot hide a bad command.
pub fn launch(client: &Client) -> Result<Launch, AcpError> {
    let words = split_command(&client.command).map_err(AcpError::Failed)?;
    let program = resolve(&words[0]).ok_or_else(|| {
        AcpError::Failed(format!(
            "“{}” was not found. Check that the CLI is installed, and that the command is the one you would type in a terminal.",
            words[0]
        ))
    })?;
    Ok(Launch {
        program: program.to_string_lossy().into_owned(),
        args: words[1..].to_vec(),
        env: vec![("PATH".into(), search_path().into())],
        saved_login: None,
    })
}

fn probe(command: &str, data_dir: &Path) -> Result<Models, AcpError> {
    let client = Client {
        id: String::new(),
        name: String::new(),
        command: command.to_string(),
    };
    let launch = launch(&client)?;
    let cwd = agents::workspace(data_dir).map_err(|e| AcpError::Failed(e.to_string()))?;
    Session::start(&launch, &cwd, Stop::default()).map(|session| session.models.clone())
}

fn explain(command: &str, error: AcpError) -> String {
    match error {
        AcpError::Stopped => "The check was stopped.".into(),
        AcpError::SignIn(detail) => format!(
            "“{command}” needs you to sign in. Sign in with that CLI in a terminal, then try again. {detail}"
        ),
        AcpError::Failed(detail) => format!(
            "“{command}” could not be used. Check the command, that the CLI is installed, and that you are signed in. {detail}"
        ),
    }
}

/// Splits a command the way a person types it, without running a shell.
/// On Windows a backslash separates folders, so it escapes nothing there.
pub fn split_command(command: &str) -> Result<Vec<String>, String> {
    split_words(command, !cfg!(windows))
}

fn split_words(command: &str, backslash_escapes: bool) -> Result<Vec<String>, String> {
    let command = command.trim();
    if command.is_empty() {
        return Err("Give the command that starts the ACP client, for example “gemini --acp”.".into());
    }
    if command.contains('\n') || command.contains('\r') {
        return Err("The command must be one line.".into());
    }
    let mut words = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    let mut chars = command.chars().peekable();
    while let Some(ch) = chars.next() {
        match quote {
            Some(mark) if ch == mark => quote = None,
            Some(_) => current.push(ch),
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch.is_whitespace() => {
                if !current.is_empty() {
                    words.push(std::mem::take(&mut current));
                }
            }
            None if ch == '\\' && backslash_escapes => {
                let Some(next) = chars.next() else {
                    return Err("The command ends with a backslash.".into());
                };
                current.push(next);
            }
            None => current.push(ch),
        }
    }
    if quote.is_some() {
        return Err("The command has a quote that is not closed.".into());
    }
    if !current.is_empty() {
        words.push(current);
    }
    if words.is_empty() {
        return Err("Give the command that starts the ACP client, for example “gemini --acp”.".into());
    }
    Ok(words)
}

fn resolve(program: &str) -> Option<PathBuf> {
    let path = Path::new(program);
    if path.is_absolute() || program.contains('/') || program.contains('\\') {
        return path.is_file().then(|| path.to_path_buf());
    }
    programs::find(program)
}

fn save(data_dir: &Path, clients: &[Client]) -> Result<(), String> {
    fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(clients).map_err(|e| e.to_string())?;
    fs::write(path(data_dir), text).map_err(|e| e.to_string())
}

fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("acp.json")
}

fn fresh_id() -> String {
    format!(
        "acp:{:x}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn a_command_keeps_quoted_words_together() {
        assert_eq!(split_command("gemini --acp").unwrap(), ["gemini", "--acp"]);
        assert_eq!(split_command("opencode-ai acp").unwrap(), ["opencode-ai", "acp"]);
        assert_eq!(
            split_command("\"my agent\" --acp").unwrap(),
            ["my agent", "--acp"]
        );
        assert!(split_command("").is_err());
        assert!(split_command("gemini \"--acp").is_err());
    }

    #[test]
    fn a_windows_path_keeps_its_backslashes() {
        assert_eq!(
            split_words(r"C:\Tools\agent.exe --acp", false).unwrap(),
            [r"C:\Tools\agent.exe", "--acp"]
        );
        assert_eq!(
            split_words(r#""C:\Program Files\agent.exe" --acp"#, false).unwrap(),
            [r"C:\Program Files\agent.exe", "--acp"]
        );
        assert_eq!(split_words(r"my\ agent --acp", true).unwrap(), ["my agent", "--acp"]);
    }

    #[test]
    fn a_missing_program_is_not_saved() {
        let dir = tempfile::tempdir().unwrap();
        let err = add(
            dir.path(),
            ClientDraft {
                name: "Missing".into(),
                command: "nozzle-missing-acp --acp".into(),
            },
        )
        .unwrap_err();
        assert!(err.contains("was not found"), "{err}");
        assert!(err.contains("CLI"), "{err}");
        assert!(load(dir.path()).is_empty());
    }

    #[test]
    fn a_client_is_saved_only_after_it_lists_its_models() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("fake_acp.py");
        let mut file = fs::File::create(&script).unwrap();
        file.write_all(FAKE.as_bytes()).unwrap();
        let python = programs::find("python3").expect("python3");
        let command = format!("{} {}", python.display(), script.display());
        let saved = add(
            dir.path(),
            ClientDraft {
                name: "Fake".into(),
                command: command.clone(),
            },
        )
        .unwrap();
        assert_eq!(saved.name, "Fake");
        assert_eq!(saved.models.available[0].id, "m1");
        assert_eq!(load(dir.path()).len(), 1);

        let broken = dir.path().join("broken.py");
        fs::write(&broken, "raise SystemExit(1)\n").unwrap();
        let err = add(
            dir.path(),
            ClientDraft {
                name: "Broken".into(),
                command: format!("{} {}", python.display(), broken.display()),
            },
        )
        .unwrap_err();
        assert!(err.contains("could not be used"), "{err}");
        assert_eq!(load(dir.path()).len(), 1);
    }

    const FAKE: &str = r#"
import json, sys
for line in sys.stdin:
    message = json.loads(line)
    if "id" not in message:
        continue
    method = message.get("method")
    if method == "initialize":
        result = {"protocolVersion": 1, "agentCapabilities": {}}
    elif method == "session/new":
        result = {
            "sessionId": "s",
            "models": {
                "currentModelId": "m1",
                "availableModels": [{"modelId": "m1", "name": "One"}],
            },
        }
    else:
        result = {}
    print(json.dumps({"jsonrpc": "2.0", "id": message["id"], "result": result}), flush=True)
"#;
}
