use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::events::Picture;
use crate::programs;
use crate::stop::Stop;
use crate::talk::Talk;

const PROTOCOL_VERSION: u64 = 1;
const AUTH_REQUIRED: i64 = -32000;
const METHOD_NOT_FOUND: i64 = -32601;
const POLL: Duration = Duration::from_millis(100);
const START_LIMIT: Duration = Duration::from_secs(60);
/// How long an agent may stay completely silent during a reply.
const SILENCE_LIMIT: Duration = Duration::from_secs(240);
const CANCEL_GRACE: Duration = Duration::from_secs(2);
const KEPT_ERRORS: usize = 2000;
/// Modes that ask before acting or cannot act at all, safest first. Plan modes are
/// left out because they make agents reply with a plan instead of a part.
const SAFE_MODES: [&str; 3] = ["read-only", "default", "ask"];

/// How to start an agent's ACP server.
#[derive(Debug, Clone)]
pub struct Launch {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    /// The `authenticate` method that loads a login the agent already has. It must
    /// be unset when there is none, because agents may then open a login page.
    pub saved_login: Option<String>,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum AcpError {
    #[error("Stopped")]
    Stopped,
    #[error("{0}")]
    SignIn(String),
    #[error("{0}")]
    Failed(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    Thought(String),
    Text(String),
    /// The agent wanted to use a tool, which Nozzle never allows.
    Refused(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Model {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Models {
    pub current: Option<String>,
    pub available: Vec<Model>,
}

/// Where the agent expects a model choice to be sent.
#[derive(Debug, Clone, PartialEq)]
enum ModelSetting {
    ConfigOption(String),
    SetModel,
}

/// One conversation with an agent over the Agent Client Protocol, which is
/// JSON-RPC with one message per line on standard input and output.
pub struct Session {
    child: Child,
    input: ChildStdin,
    messages: Receiver<Value>,
    errors: Arc<Mutex<String>>,
    next_id: u64,
    id: String,
    setting: Option<ModelSetting>,
    pub models: Models,
    pub takes_images: bool,
    stop: Stop,
}

impl Session {
    pub fn start(launch: &Launch, cwd: &Path, stop: Stop) -> Result<Self, AcpError> {
        let mut child = programs::command(&launch.program)
            .args(&launch.args)
            .envs(launch.env.iter().map(|(k, v)| (k, v)))
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| AcpError::Failed(format!("{} could not start: {e}", launch.program)))?;
        let (Some(input), Some(output), Some(mut stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(AcpError::Failed("the agent has no input or output".into()));
        };

        let (send, messages) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                // Some agents print a banner before the protocol starts.
                if let Ok(message) = serde_json::from_str(&line) {
                    if send.send(message).is_err() {
                        break;
                    }
                }
            }
        });
        let errors = Arc::new(Mutex::new(String::new()));
        let kept = errors.clone();
        thread::spawn(move || {
            let mut chunk = [0; 1024];
            while let Ok(n @ 1..) = stderr.read(&mut chunk) {
                let Ok(mut kept) = kept.lock() else { break };
                kept.push_str(&String::from_utf8_lossy(&chunk[..n]));
                while kept.len() > KEPT_ERRORS {
                    kept.remove(0);
                }
            }
        });

        let mut session = Self {
            child,
            input,
            messages,
            errors,
            next_id: 0,
            id: String::new(),
            setting: None,
            models: Models::default(),
            takes_images: false,
            stop,
        };
        session.open(cwd, launch.saved_login.as_deref())?;
        Ok(session)
    }

    fn open(&mut self, cwd: &Path, saved_login: Option<&str>) -> Result<(), AcpError> {
        let hello = self.request(
            "initialize",
            json!({
                "protocolVersion": PROTOCOL_VERSION,
                "clientCapabilities": {
                    "fs": { "readTextFile": false, "writeTextFile": false },
                    "terminal": false,
                },
                "clientInfo": {
                    "name": "nozzle",
                    "title": "Nozzle",
                    "version": env!("CARGO_PKG_VERSION"),
                },
            }),
            START_LIMIT,
            &mut |_| {},
        )?;
        self.takes_images = hello
            .pointer("/agentCapabilities/promptCapabilities/image")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let params = json!({
            "cwd": cwd,
            "mcpServers": [],
            // Only Claude's adapter reads this. It leaves Claude no tools to ask for.
            "_meta": { "claudeCode": { "options": { "tools": [], "strictMcpConfig": true } } },
        });
        if let Some(method) = saved_login {
            let login = json!({ "methodId": method });
            self.request("authenticate", login, START_LIMIT, &mut |_| {})?;
        }
        let created = self.request("session/new", params, START_LIMIT, &mut |_| {})?;
        self.id = created["sessionId"]
            .as_str()
            .ok_or_else(|| AcpError::Failed("the agent did not open a session".into()))?
            .to_string();
        (self.models, self.setting) = read_models(&created);
        self.restrict(&created)
    }

    /// Several agents start in a mode that approves its own tool use.
    fn restrict(&mut self, created: &Value) -> Result<(), AcpError> {
        let Some((method, params)) = safe_mode(created, &self.id) else {
            return Ok(());
        };
        self.request(method, params, START_LIMIT, &mut |_| {}).map(|_| ()).map_err(|e| match e {
            AcpError::Failed(why) => {
                AcpError::Failed(format!("it could not be limited to safe actions: {why}"))
            }
            other => other,
        })
    }

    pub fn set_model(&mut self, model: &str) -> Result<(), AcpError> {
        if self.models.current.as_deref() == Some(model) {
            return Ok(());
        }
        if !self.models.available.iter().any(|m| m.id == model) {
            return Err(AcpError::Failed(format!("the model {model} is no longer available")));
        }
        let id = self.id.clone();
        let (method, params) = match self.setting.clone() {
            Some(ModelSetting::ConfigOption(option)) => (
                "session/set_config_option",
                json!({ "sessionId": id, "configId": option, "value": model }),
            ),
            Some(ModelSetting::SetModel) => {
                ("session/set_model", json!({ "sessionId": id, "modelId": model }))
            }
            None => return Ok(()),
        };
        self.request(method, params, START_LIMIT, &mut |_| {})?;
        self.models.current = Some(model.to_string());
        Ok(())
    }

    /// Sends a message and returns the full text of the reply.
    pub fn ask(
        &mut self,
        text: &str,
        pictures: &[Picture],
        on_update: &mut dyn FnMut(Update),
    ) -> Result<String, AcpError> {
        let mut blocks = vec![json!({ "type": "text", "text": text })];
        if self.takes_images {
            blocks.extend(pictures.iter().map(|picture| {
                json!({ "type": "image", "mimeType": picture.mime, "data": picture.data })
            }));
        }
        let mut reply = String::new();
        let params = json!({ "sessionId": self.id, "prompt": blocks });
        let mut paused = false;
        let done = self.request("session/prompt", params, SILENCE_LIMIT, &mut |update| {
            if let Update::Text(text) = &update {
                // Words before more thinking are notes on the work, not the answer.
                if paused && !reply.contains("```") {
                    reply.clear();
                }
                reply.push_str(text);
            }
            paused = !matches!(update, Update::Text(_));
            on_update(update);
        })?;
        match done["stopReason"].as_str() {
            Some("refusal") => Err(AcpError::Failed("the agent refused this request".into())),
            Some("max_tokens") => Err(AcpError::Failed("the reply was too long to finish".into())),
            Some("cancelled") => Err(AcpError::Stopped),
            _ => Ok(reply),
        }
    }

    fn send(&mut self, message: &Value) -> Result<(), AcpError> {
        writeln!(self.input, "{message}")
            .and_then(|()| self.input.flush())
            .map_err(|_| self.exited())
    }

    /// Sends a request and handles everything else the agent says until its answer
    /// arrives. `limit` is the longest allowed silence.
    fn request(
        &mut self,
        method: &str,
        params: Value,
        limit: Duration,
        on_update: &mut dyn FnMut(Update),
    ) -> Result<Value, AcpError> {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
        let mut heard = Instant::now();
        loop {
            if self.stop.is_set() {
                self.cancel();
                return Err(AcpError::Stopped);
            }
            let message = match self.messages.recv_timeout(POLL) {
                Ok(message) => message,
                Err(RecvTimeoutError::Timeout) if heard.elapsed() > limit => {
                    return Err(AcpError::Failed(format!(
                        "no answer for {} seconds",
                        limit.as_secs()
                    )));
                }
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return Err(self.exited()),
            };
            heard = Instant::now();
            if message.get("method").is_some() {
                self.handle(&message, on_update)?;
            } else if message["id"] == json!(id) {
                return match message.get("error").filter(|e| !e.is_null()) {
                    Some(error) => Err(read_error(error)),
                    None => Ok(message["result"].clone()),
                };
            }
        }
    }

    fn handle(
        &mut self,
        message: &Value,
        on_update: &mut dyn FnMut(Update),
    ) -> Result<(), AcpError> {
        let params = &message["params"];
        let Some(id) = message.get("id").filter(|id| !id.is_null()) else {
            if message["method"] == "session/update" {
                if let Some(update) = read_update(&params["update"]) {
                    on_update(update);
                }
            }
            return Ok(());
        };
        if message["method"] == "session/request_permission" {
            let title = params.pointer("/toolCall/title").and_then(Value::as_str);
            on_update(Update::Refused(title.unwrap_or("a tool").to_string()));
            return self.send(&json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "outcome": refusal(&params["options"]) },
            }));
        }
        self.send(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": METHOD_NOT_FOUND, "message": "Nozzle does not offer this" },
        }))
    }

    /// Asks the agent to end its turn, so it does not keep working unseen.
    fn cancel(&mut self) {
        let params = json!({ "sessionId": self.id });
        let sent = self.send(&json!({
            "jsonrpc": "2.0",
            "method": "session/cancel",
            "params": params,
        }));
        let started = Instant::now();
        while sent.is_ok() && started.elapsed() < CANCEL_GRACE {
            match self.messages.recv_timeout(POLL) {
                Ok(message) if message.get("result").is_some() => break,
                Err(RecvTimeoutError::Disconnected) => break,
                Ok(_) | Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }

    fn exited(&mut self) -> AcpError {
        // The error stream is read on another thread and may lag behind the exit.
        thread::sleep(POLL);
        let errors = self.errors.lock().map(|e| e.clone()).unwrap_or_default();
        let last = errors.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or_default();
        AcpError::Failed(if last.is_empty() {
            "it closed unexpectedly".into()
        } else {
            format!("it closed unexpectedly: {}", last.trim())
        })
    }
}

impl Talk for Session {
    fn takes_images(&self) -> bool {
        self.takes_images
    }

    fn ask(
        &mut self,
        text: &str,
        pictures: &[Picture],
        on_update: &mut dyn FnMut(Update),
    ) -> Result<String, AcpError> {
        Session::ask(self, text, pictures, on_update)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        programs::end(&mut self.child);
    }
}

fn refusal(options: &Value) -> Value {
    let options = options.as_array().map(Vec::as_slice).unwrap_or_default();
    let of_kind = |kind: &str| options.iter().find(|o| o["kind"] == kind);
    match of_kind("reject_once").or_else(|| of_kind("reject_always")) {
        Some(option) => json!({ "outcome": "selected", "optionId": option["optionId"] }),
        None => json!({ "outcome": "cancelled" }),
    }
}

fn read_update(update: &Value) -> Option<Update> {
    let text = || update.pointer("/content/text").and_then(Value::as_str).map(str::to_string);
    match update["sessionUpdate"].as_str()? {
        "agent_message_chunk" => text().map(Update::Text),
        "agent_thought_chunk" => text().map(Update::Thought),
        _ => None,
    }
}

fn read_error(error: &Value) -> AcpError {
    let message = error["message"].as_str().unwrap_or("unknown error");
    // The detail usually says more than the generic message around it.
    let detail = ["/data/message", "/data/details", "/data/error", "/data"]
        .iter()
        .find_map(|at| error.pointer(at).and_then(Value::as_str))
        .unwrap_or(message)
        .to_string();
    if error["code"] == AUTH_REQUIRED {
        AcpError::SignIn(detail)
    } else {
        AcpError::Failed(detail)
    }
}

/// The request that moves a new session to its safest mode, if it needs one.
fn safe_mode(created: &Value, session: &str) -> Option<(&'static str, Value)> {
    let options = created["configOptions"].as_array().map(Vec::as_slice).unwrap_or_default();
    let pick = |ids: Vec<&str>, current: &Value| {
        let mode = SAFE_MODES.into_iter().find(|mode| ids.contains(mode))?;
        (current != mode).then_some(mode)
    };
    if let Some(option) = options.iter().find(|o| o["category"] == "mode" || o["id"] == "mode") {
        let entries = option["options"].as_array().map(Vec::as_slice).unwrap_or_default();
        let ids = entries.iter().filter_map(|m| m["value"].as_str()).collect();
        let mode = pick(ids, &option["currentValue"])?;
        return Some((
            "session/set_config_option",
            json!({ "sessionId": session, "configId": option["id"], "value": mode }),
        ));
    }
    let modes = &created["modes"];
    let entries = modes["availableModes"].as_array()?;
    let ids = entries.iter().filter_map(|m| m["id"].as_str()).collect();
    let mode = pick(ids, &modes["currentModeId"])?;
    Some(("session/set_mode", json!({ "sessionId": session, "modeId": mode })))
}

fn read_models(created: &Value) -> (Models, Option<ModelSetting>) {
    let options = created["configOptions"].as_array().map(Vec::as_slice).unwrap_or_default();
    let choice = options.iter().find(|o| o["category"] == "model" || o["id"] == "model");
    if let Some((option, id)) = choice.and_then(|o| Some((o, o["id"].as_str()?))) {
        let entries = option["options"].as_array().map(Vec::as_slice).unwrap_or_default();
        // Options are either a flat list or grouped, for example by provider.
        let flat = entries.iter().flat_map(|entry| match entry["options"].as_array() {
            Some(group) => group.iter().collect(),
            None => vec![entry],
        });
        let models = Models {
            current: option["currentValue"].as_str().map(str::to_string),
            available: flat.filter_map(|m| read_model(m, "value")).collect(),
        };
        return (models, Some(ModelSetting::ConfigOption(id.to_string())));
    }
    let Some(available) = created.pointer("/models/availableModels").and_then(Value::as_array)
    else {
        return (Models::default(), None);
    };
    let models = Models {
        current: created
            .pointer("/models/currentModelId")
            .and_then(Value::as_str)
            .map(str::to_string),
        available: available.iter().filter_map(|m| read_model(m, "modelId")).collect(),
    };
    (models, Some(ModelSetting::SetModel))
}

fn read_model(entry: &Value, key: &str) -> Option<Model> {
    let id = entry[key].as_str()?;
    Some(Model {
        id: id.to_string(),
        name: entry["name"].as_str().unwrap_or(id).to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_requests_are_always_refused() {
        let options = json!([
            { "optionId": "yes", "kind": "allow_always" },
            { "optionId": "no", "kind": "reject_once" },
        ]);
        assert_eq!(refusal(&options), json!({ "outcome": "selected", "optionId": "no" }));
        let only_yes = json!([{ "optionId": "yes", "kind": "allow_once" }]);
        assert_eq!(refusal(&only_yes), json!({ "outcome": "cancelled" }));
    }

    #[test]
    fn models_are_read_from_every_known_shape() {
        let flat = json!({ "configOptions": [{
            "id": "llm", "category": "model", "currentValue": "a",
            "options": [{ "value": "a", "name": "A" }, { "value": "b" }],
        }] });
        let (models, setting) = read_models(&flat);
        assert_eq!(models.current.as_deref(), Some("a"));
        assert_eq!(models.available[1].name, "b");
        assert_eq!(setting, Some(ModelSetting::ConfigOption("llm".into())));

        let grouped = json!({ "configOptions": [{
            "id": "model", "options": [{ "group": "x", "options": [{ "value": "a" }] }],
        }] });
        assert_eq!(read_models(&grouped).0.available.len(), 1);

        let older = json!({ "models": {
            "currentModelId": "m", "availableModels": [{ "modelId": "m", "name": "M" }],
        } });
        assert_eq!(read_models(&older).1, Some(ModelSetting::SetModel));
        assert_eq!(read_models(&json!({})), (Models::default(), None));
    }

    #[test]
    fn sessions_move_to_their_safest_mode() {
        let option = |current: &str| {
            json!({ "configOptions": [{
                "id": "mode", "category": "mode", "currentValue": current,
                "options": [{ "value": "auto" }, { "value": "plan" }, { "value": "default" }],
            }] })
        };
        let (method, params) = safe_mode(&option("auto"), "s").unwrap();
        assert_eq!(method, "session/set_config_option");
        assert_eq!(params["value"], "default");
        assert_eq!(safe_mode(&option("default"), "s"), None);

        let older = json!({ "modes": {
            "currentModeId": "agent", "availableModes": [{ "id": "agent" }, { "id": "read-only" }],
        } });
        let (method, params) = safe_mode(&older, "s").unwrap();
        assert_eq!((method, &params["modeId"]), ("session/set_mode", &json!("read-only")));
    }

    #[test]
    fn a_missing_login_is_told_apart_from_a_failure() {
        let auth = json!({ "code": -32000, "message": "Authentication required" });
        assert_eq!(read_error(&auth), AcpError::SignIn("Authentication required".into()));
        let other = json!({ "code": -32603, "message": "Internal error", "data": "no credit" });
        assert_eq!(read_error(&other), AcpError::Failed("no credit".into()));
    }
}
