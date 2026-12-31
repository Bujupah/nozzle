use std::io::{BufRead, BufReader};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::acp::{AcpError, Model, Models, Update};
use crate::connections::{self, Connection, Protocol};
use crate::events::Picture;
use crate::keys;
use crate::stop::Stop;
use crate::talk::Talk;

const POLL: Duration = Duration::from_millis(100);
/// How long a model may stay completely silent during a reply.
const SILENCE: Duration = Duration::from_secs(240);
const MAX_TOKENS: u32 = 16_000;

/// One conversation with a model reached by an API key. Each ask resends the
/// conversation so far, because these services keep nothing between calls.
pub struct Chat {
    connection: Connection,
    key: Option<String>,
    model: String,
    history: Vec<Value>,
    stop: Stop,
    pub models: Models,
    pub takes_images: bool,
    thinking: bool,
}

impl Chat {
    pub fn open(connection: Connection, model: Option<String>, stop: Stop) -> Result<Self, AcpError> {
        connections::check_base(&connection.base, connection.needs_key).map_err(AcpError::Failed)?;
        let key = if connection.needs_key {
            Some(
                keys::load(&connection.id)
                    .map_err(AcpError::Failed)?
                    .filter(|k| !k.is_empty())
                    .ok_or_else(|| {
                        AcpError::Failed(format!(
                            "{} has no API key. Add one in Settings.",
                            connection.name
                        ))
                    })?,
            )
        } else {
            keys::load(&connection.id).ok().flatten().filter(|k| !k.is_empty())
        };
        let models = list_models(&connection, key.as_deref(), &stop)?;
        let model = model
            .or_else(|| models.current.clone())
            .or_else(|| models.available.first().map(|m| m.id.clone()))
            .ok_or_else(|| {
                AcpError::Failed(format!("{} did not list any models.", connection.name))
            })?;
        if !models.available.iter().any(|m| m.id == model) {
            return Err(AcpError::Failed(format!("the model {model} is no longer available")));
        }
        let chosen = models.available.iter().find(|m| m.id == model);
        Ok(Self {
            takes_images: chosen.is_none_or(|m| !m.name.contains("text-only")),
            thinking: connection.protocol == Protocol::Anthropic,
            connection,
            key,
            model,
            history: Vec::new(),
            stop,
            models,
        })
    }
}

impl Talk for Chat {
    fn takes_images(&self) -> bool {
        self.takes_images
    }

    fn ask(
        &mut self,
        text: &str,
        pictures: &[Picture],
        on_update: &mut dyn FnMut(Update),
    ) -> Result<String, AcpError> {
        let pictures = if self.takes_images { pictures } else { &[] };
        match self.complete(text, pictures, on_update) {
            Err(AcpError::Failed(why)) if !pictures.is_empty() && rejects_pictures(&why) => {
                self.takes_images = false;
                self.complete(text, &[], on_update)
            }
            other => other,
        }
    }
}

impl Chat {
    fn complete(
        &mut self,
        text: &str,
        pictures: &[Picture],
        on_update: &mut dyn FnMut(Update),
    ) -> Result<String, AcpError> {
        let user = user_message(self.connection.protocol, text, pictures);
        let mut messages = self.history.clone();
        messages.push(user.clone());
        let body = request_body(self.connection.protocol, &self.model, &messages, self.thinking);
        let lines = post_stream(&self.connection, self.key.as_deref(), &body, &self.stop)?;
        let mut reply = String::new();
        let mut heard = Instant::now();
        loop {
            if self.stop.is_set() {
                return Err(AcpError::Stopped);
            }
            match lines.recv_timeout(POLL) {
                Ok(Line::Text(text)) => {
                    heard = Instant::now();
                    reply.push_str(&text);
                    on_update(Update::Text(text));
                }
                Ok(Line::Thought(text)) => {
                    heard = Instant::now();
                    on_update(Update::Thought(text));
                }
                Ok(Line::Done) => break,
                Ok(Line::Failed(why)) => return Err(explain(&self.connection, &why)),
                Err(RecvTimeoutError::Timeout) if heard.elapsed() > SILENCE => {
                    return Err(AcpError::Failed(format!(
                        "{} sent no answer for {} seconds.",
                        self.connection.name,
                        SILENCE.as_secs()
                    )));
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(AcpError::Failed(format!(
                        "{} closed the connection.",
                        self.connection.name
                    )));
                }
            }
        }
        if reply.trim().is_empty() {
            return Err(AcpError::Failed(format!(
                "{} sent an empty reply.",
                self.connection.name
            )));
        }
        self.history.push(user);
        self.history.push(assistant_message(self.connection.protocol, &reply));
        Ok(reply)
    }
}

enum Line {
    Text(String),
    Thought(String),
    Done,
    Failed(String),
}

/// Asks a connection which models it offers.
pub fn list_models(
    connection: &Connection,
    key: Option<&str>,
    stop: &Stop,
) -> Result<Models, AcpError> {
    if stop.is_set() {
        return Err(AcpError::Stopped);
    }
    let url = match connection.protocol {
        Protocol::Anthropic => format!("{}/v1/models?limit=1000", connection.base.trim_end_matches('/')),
        Protocol::Openai => format!("{}/models", connection.base.trim_end_matches('/')),
    };
    let mut request = agent().get(&url);
    request = authorize(request, connection, key);
    let mut response = request.call().map_err(|e| transport(&connection.name, e))?;
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().unwrap_or_default();
    if status >= 400 {
        return Err(status_error(connection, status, &text));
    }
    let value: Value = serde_json::from_str(&text).map_err(|_| {
        AcpError::Failed(format!("{} sent a model list that could not be read.", connection.name))
    })?;
    let mut available = Vec::new();
    let rows = value["data"].as_array().cloned().unwrap_or_default();
    for row in rows {
        let Some(id) = row["id"].as_str() else { continue };
        if !chat_model(id) {
            continue;
        }
        let name = row["display_name"]
            .as_str()
            .or_else(|| row["name"].as_str())
            .unwrap_or(id);
        available.push(Model {
            id: id.to_string(),
            name: name.to_string(),
        });
    }
    if connection.protocol == Protocol::Anthropic {
        available.reverse();
    }
    let current = available.first().map(|m| m.id.clone());
    Ok(Models { current, available })
}

fn post_stream(
    connection: &Connection,
    key: Option<&str>,
    body: &Value,
    stop: &Stop,
) -> Result<Receiver<Line>, AcpError> {
    let url = match connection.protocol {
        Protocol::Anthropic => format!("{}/v1/messages", connection.base.trim_end_matches('/')),
        Protocol::Openai => format!("{}/chat/completions", connection.base.trim_end_matches('/')),
    };
    let connection = connection.clone();
    let key = key.map(str::to_string);
    let body = body.clone();
    let stop = stop.clone();
    let (send, lines) = mpsc::channel();
    thread::spawn(move || {
        let mut request = agent().post(&url).header("content-type", "application/json");
        request = authorize(request, &connection, key.as_deref());
        let response = request.send_json(&body);
        let mut response = match response {
            Ok(response) => response,
            Err(err) => {
                let _ = send.send(Line::Failed(transport(&connection.name, err).to_string()));
                return;
            }
        };
        let status = response.status().as_u16();
        if status >= 400 {
            let text = response.body_mut().read_to_string().unwrap_or_default();
            let _ = send.send(Line::Failed(status_error(&connection, status, &text).to_string()));
            return;
        }
        let reader = BufReader::new(response.body_mut().as_reader());
        for line in reader.lines() {
            if stop.is_set() {
                return;
            }
            let Ok(line) = line else { break };
            if let Some(parsed) = read_line(connection.protocol, &line) {
                let done = matches!(parsed, Line::Done | Line::Failed(_));
                if send.send(parsed).is_err() || done {
                    return;
                }
            }
        }
        let _ = send.send(Line::Done);
    });
    Ok(lines)
}

fn read_line(protocol: Protocol, line: &str) -> Option<Line> {
    let data = line.strip_prefix("data:")?.trim();
    if data.is_empty() {
        return None;
    }
    if data == "[DONE]" {
        return Some(Line::Done);
    }
    let value: Value = serde_json::from_str(data).ok()?;
    match protocol {
        Protocol::Openai => {
            if let Some(message) = value.pointer("/error/message").and_then(Value::as_str) {
                return Some(Line::Failed(message.to_string()));
            }
            let delta = value.pointer("/choices/0/delta")?;
            if let Some(text) = delta["content"].as_str().filter(|t| !t.is_empty()) {
                return Some(Line::Text(text.to_string()));
            }
            let thought = delta["reasoning_content"]
                .as_str()
                .or_else(|| delta["reasoning"].as_str())
                .filter(|t| !t.is_empty())?;
            Some(Line::Thought(thought.to_string()))
        }
        Protocol::Anthropic => match value["type"].as_str()? {
            "content_block_delta" => {
                let delta = &value["delta"];
                if let Some(text) = delta["text"].as_str().filter(|t| !t.is_empty()) {
                    Some(Line::Text(text.to_string()))
                } else {
                    delta["thinking"]
                        .as_str()
                        .filter(|t| !t.is_empty())
                        .map(|text| Line::Thought(text.to_string()))
                }
            }
            "error" => Some(Line::Failed(
                value
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("the model stopped with an error")
                    .to_string(),
            )),
            "message_stop" => Some(Line::Done),
            _ => None,
        },
    }
}

fn request_body(protocol: Protocol, model: &str, messages: &[Value], thinking: bool) -> Value {
    match protocol {
        Protocol::Openai => json!({
            "model": model,
            "stream": true,
            "messages": messages,
        }),
        Protocol::Anthropic => {
            let mut body = json!({
                "model": model,
                "max_tokens": MAX_TOKENS,
                "stream": true,
                "messages": messages,
            });
            if thinking {
                body["thinking"] = json!({ "type": "adaptive", "display": "summarized" });
            }
            body
        }
    }
}

fn user_message(protocol: Protocol, text: &str, pictures: &[Picture]) -> Value {
    match protocol {
        Protocol::Openai => {
            if pictures.is_empty() {
                json!({ "role": "user", "content": text })
            } else {
                let mut content = vec![json!({ "type": "text", "text": text })];
                content.extend(pictures.iter().map(|picture| {
                    json!({
                        "type": "image_url",
                        "image_url": { "url": format!("data:{};base64,{}", picture.mime, picture.data) },
                    })
                }));
                json!({ "role": "user", "content": content })
            }
        }
        Protocol::Anthropic => {
            let mut content = vec![json!({ "type": "text", "text": text })];
            content.extend(pictures.iter().map(|picture| {
                json!({
                    "type": "image",
                    "source": { "type": "base64", "media_type": picture.mime, "data": picture.data },
                })
            }));
            json!({ "role": "user", "content": content })
        }
    }
}

fn assistant_message(protocol: Protocol, text: &str) -> Value {
    match protocol {
        Protocol::Openai => json!({ "role": "assistant", "content": text }),
        Protocol::Anthropic => json!({
            "role": "assistant",
            "content": [{ "type": "text", "text": text }],
        }),
    }
}

fn authorize<B>(
    request: ureq::RequestBuilder<B>,
    connection: &Connection,
    key: Option<&str>,
) -> ureq::RequestBuilder<B> {
    let request = match (connection.protocol, key) {
        (Protocol::Anthropic, Some(key)) => request
            .header("x-api-key", key)
            .header("anthropic-version", "2023-06-01"),
        (Protocol::Openai, Some(key)) => request.header("authorization", &format!("Bearer {key}")),
        (_, None) => request,
    };
    if connection.preset == "openrouter" {
        request.header("x-title", "Nozzle")
    } else {
        request
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_per_read(Some(Duration::from_secs(2)))
        .build()
        .into()
}

fn chat_model(id: &str) -> bool {
    let id = id.to_ascii_lowercase();
    ![
        "embed",
        "whisper",
        "tts",
        "dall-e",
        "dalle",
        "imagen",
        "audio",
        "realtime",
        "moderation",
        "transcribe",
        "speech",
        "sora",
    ]
    .iter()
    .any(|bad| id.contains(bad))
}

fn rejects_pictures(why: &str) -> bool {
    let why = why.to_ascii_lowercase();
    why.contains("image") || why.contains("vision") || why.contains("picture")
}

fn status_error(connection: &Connection, status: u16, body: &str) -> AcpError {
    let detail = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| {
            v.pointer("/error/message")
                .or_else(|| v.pointer("/error/error/message"))
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| body.chars().take(180).collect());
    let bad_key = matches!(status, 401 | 403)
        || (status == 400 && matches!(connection.preset.as_str(), "gemini" | "xai"));
    if bad_key {
        AcpError::Failed(format!(
            "{} did not accept the API key. Check it in Settings.",
            connection.name
        ))
    } else if detail.trim().is_empty() {
        AcpError::Failed(format!("{} answered with status {status}.", connection.name))
    } else {
        AcpError::Failed(format!("{}: {detail}", connection.name))
    }
}

fn transport(name: &str, err: ureq::Error) -> AcpError {
    AcpError::Failed(format!("{name} could not be reached: {err}"))
}

fn explain(connection: &Connection, why: &str) -> AcpError {
    if why.contains("API key") {
        AcpError::Failed(why.to_string())
    } else {
        AcpError::Failed(format!("{} stopped with an error: {why}", connection.name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use crate::connections::Protocol;

    fn serve(reply: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        thread::spawn(move || {
            for _ in 0..4 {
                let Ok((mut stream, _)) = listener.accept() else { return };
                read_request(&mut stream);
                let body = reply;
                let response = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
            }
        });
        format!("http://{addr}")
    }

    /// Reads all of it. Windows drops a connection that is closed with some left unread.
    fn read_request(stream: &mut std::net::TcpStream) {
        let mut request = Vec::new();
        let mut buf = [0; 4096];
        loop {
            match stream.read(&mut buf) {
                Ok(0) | Err(_) => return,
                Ok(n) => request.extend_from_slice(&buf[..n]),
            }
            let text = String::from_utf8_lossy(&request).to_ascii_lowercase();
            let Some((head, _)) = text.split_once("\r\n\r\n") else { continue };
            let length = head
                .lines()
                .find_map(|line| line.strip_prefix("content-length:")?.trim().parse().ok())
                .unwrap_or(0);
            if request.len() >= head.len() + 4 + length {
                return;
            }
        }
    }

    fn connection(base: String, protocol: Protocol) -> Connection {
        Connection {
            id: "api:test".into(),
            name: "Test".into(),
            preset: "custom".into(),
            protocol,
            base,
            needs_key: false,
        }
    }

    #[test]
    fn openai_replies_are_read_as_they_arrive() {
        let base = serve(concat!(
            "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"think\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"A cube.\"}}]}\n\n",
            "data: [DONE]\n\n",
        ));
        // The mock answers every path with the stream, including the model list.
        let models = concat!(
            "{\"data\":[{\"id\":\"cube-model\"},{\"id\":\"text-embedding-3\"}]}",
        );
        let _ = models;
        let mut chat = Chat {
            connection: connection(base, Protocol::Openai),
            key: None,
            model: "cube-model".into(),
            history: Vec::new(),
            stop: Stop::default(),
            models: Models::default(),
            takes_images: true,
            thinking: false,
        };
        let mut seen = String::new();
        let reply = chat
            .ask("a cube", &[], &mut |update| {
                if let Update::Text(text) = update {
                    seen.push_str(&text);
                }
            })
            .unwrap();
        assert_eq!(reply, "A cube.");
        assert_eq!(seen, "A cube.");
        assert_eq!(chat.history.len(), 2);
    }

    #[test]
    fn anthropic_replies_are_read_as_they_arrive() {
        let base = serve(concat!(
            "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"hmm\"}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"A box.\"}}\n\n",
            "data: {\"type\":\"message_stop\"}\n\n",
        ));
        let mut chat = Chat {
            connection: connection(base, Protocol::Anthropic),
            key: None,
            model: "claude".into(),
            history: Vec::new(),
            stop: Stop::default(),
            models: Models::default(),
            takes_images: true,
            thinking: false,
        };
        let reply = chat.ask("a box", &[], &mut |_| {}).unwrap();
        assert_eq!(reply, "A box.");
    }

    #[test]
    fn embedding_models_are_left_out() {
        assert!(chat_model("gpt-4.1"));
        assert!(!chat_model("text-embedding-3-large"));
        assert!(!chat_model("whisper-1"));
    }
}
