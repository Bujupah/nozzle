use std::fs;
use std::net::{IpAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::keys;

/// How a connection talks to its server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    Openai,
    Anthropic,
}

/// A known service the user can add with little more than a key.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub protocol: Protocol,
    pub base: &'static str,
    pub needs_key: bool,
}

pub const PRESETS: [Preset; 10] = [
    Preset {
        id: "openai",
        name: "OpenAI",
        protocol: Protocol::Openai,
        base: "https://api.openai.com/v1",
        needs_key: true,
    },
    Preset {
        id: "anthropic",
        name: "Anthropic",
        protocol: Protocol::Anthropic,
        base: "https://api.anthropic.com",
        needs_key: true,
    },
    Preset {
        id: "gemini",
        name: "Google Gemini",
        protocol: Protocol::Openai,
        base: "https://generativelanguage.googleapis.com/v1beta/openai",
        needs_key: true,
    },
    Preset {
        id: "openrouter",
        name: "OpenRouter",
        protocol: Protocol::Openai,
        base: "https://openrouter.ai/api/v1",
        needs_key: true,
    },
    Preset {
        id: "xai",
        name: "xAI",
        protocol: Protocol::Openai,
        base: "https://api.x.ai/v1",
        needs_key: true,
    },
    Preset {
        id: "mistral",
        name: "Mistral",
        protocol: Protocol::Openai,
        base: "https://api.mistral.ai/v1",
        needs_key: true,
    },
    Preset {
        id: "deepseek",
        name: "DeepSeek",
        protocol: Protocol::Openai,
        base: "https://api.deepseek.com",
        needs_key: true,
    },
    Preset {
        id: "groq",
        name: "Groq",
        protocol: Protocol::Openai,
        base: "https://api.groq.com/openai/v1",
        needs_key: true,
    },
    Preset {
        id: "ollama",
        name: "Ollama",
        protocol: Protocol::Openai,
        base: "http://127.0.0.1:11434/v1",
        needs_key: false,
    },
    Preset {
        id: "lmstudio",
        name: "LM Studio",
        protocol: Protocol::Openai,
        base: "http://127.0.0.1:1234/v1",
        needs_key: false,
    },
];

/// A model service the user added. The key is stored apart from this.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Connection {
    pub id: String,
    pub name: String,
    pub preset: String,
    pub protocol: Protocol,
    pub base: String,
    pub needs_key: bool,
}

/// What the settings window shows. The key itself is never included.
#[derive(Debug, Clone, Serialize)]
pub struct ConnectionInfo {
    pub id: String,
    pub name: String,
    pub preset: String,
    pub protocol: Protocol,
    pub base: String,
    pub needs_key: bool,
    pub has_key: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub connections: Vec<Connection>,
    /// How many versions a model may write while checking its own work.
    #[serde(default = "default_checks")]
    pub checks: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            connections: Vec::new(),
            checks: default_checks(),
        }
    }
}

fn default_checks() -> u32 {
    3
}

/// Values the settings window sends when a connection is added or changed.
#[derive(Debug, Clone, Deserialize)]
pub struct ConnectionDraft {
    pub id: Option<String>,
    pub name: String,
    pub preset: String,
    pub protocol: Protocol,
    pub base: String,
    pub needs_key: bool,
    /// Absent means leave the saved key alone. Empty means remove it.
    pub key: Option<String>,
}

pub fn load(data_dir: &Path) -> Settings {
    fs::read_to_string(path(data_dir))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save(data_dir: &Path, settings: &Settings) -> Result<(), String> {
    fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    fs::write(path(data_dir), text).map_err(|e| e.to_string())
}

pub fn list(data_dir: &Path) -> Vec<ConnectionInfo> {
    load(data_dir)
        .connections
        .into_iter()
        .map(|connection| ConnectionInfo {
            has_key: !connection.needs_key || keys::has(&connection.id),
            id: connection.id,
            name: connection.name,
            preset: connection.preset,
            protocol: connection.protocol,
            base: connection.base,
            needs_key: connection.needs_key,
        })
        .collect()
}

pub fn get(data_dir: &Path, id: &str) -> Option<Connection> {
    load(data_dir).connections.into_iter().find(|c| c.id == id)
}

/// Adds or updates a connection. Returns it without the key.
pub fn put(data_dir: &Path, draft: ConnectionDraft) -> Result<ConnectionInfo, String> {
    let base = draft.base.trim().trim_end_matches('/').to_string();
    check_base(&base, draft.needs_key || draft.key.as_deref().is_some_and(|k| !k.is_empty()))?;
    let name = draft.name.trim();
    if name.is_empty() {
        return Err("Give this connection a name.".into());
    }
    let mut settings = load(data_dir);
    let id = draft.id.filter(|id| !id.is_empty()).unwrap_or_else(fresh_id);
    if let Some(key) = &draft.key {
        keys::save(&id, key)?;
    }
    if draft.needs_key && !keys::has(&id) {
        return Err("Add an API key for this connection.".into());
    }
    let connection = Connection {
        id: id.clone(),
        name: name.to_string(),
        preset: draft.preset,
        protocol: draft.protocol,
        base,
        needs_key: draft.needs_key,
    };
    match settings.connections.iter_mut().find(|c| c.id == id) {
        Some(slot) => *slot = connection.clone(),
        None => settings.connections.push(connection.clone()),
    }
    save(data_dir, &settings)?;
    Ok(ConnectionInfo {
        has_key: !connection.needs_key || keys::has(&connection.id),
        id: connection.id,
        name: connection.name,
        preset: connection.preset,
        protocol: connection.protocol,
        base: connection.base,
        needs_key: connection.needs_key,
    })
}

pub fn remove(data_dir: &Path, id: &str) -> Result<(), String> {
    let mut settings = load(data_dir);
    settings.connections.retain(|c| c.id != id);
    save(data_dir, &settings)?;
    keys::forget(id)
}

pub fn set_checks(data_dir: &Path, checks: u32) -> Result<Settings, String> {
    let mut settings = load(data_dir);
    settings.checks = checks.clamp(1, 3);
    save(data_dir, &settings)?;
    Ok(settings)
}

pub fn ready(connection: &Connection) -> bool {
    !connection.needs_key || keys::has(&connection.id)
}

fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("models.json")
}

fn fresh_id() -> String {
    format!("api:{:x}", std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default())
}

/// A key may travel over plain HTTP only to this computer or a private network.
pub fn check_base(base: &str, keyed: bool) -> Result<(), String> {
    let url = base.trim();
    let Some((scheme, rest)) = url.split_once("://") else {
        return Err("The address must start with https:// or http://.".into());
    };
    if scheme != "https" && scheme != "http" {
        return Err("The address must start with https:// or http://.".into());
    }
    let host = rest.split(['/', ':']).next().unwrap_or_default();
    if host.is_empty() {
        return Err("The address needs a host name.".into());
    }
    if scheme == "http" && keyed && !local_or_private(host) {
        return Err(
            "An API key can only be sent over http to this computer or a private network.".into(),
        );
    }
    Ok(())
}

fn local_or_private(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") || host.ends_with(".localhost") {
        return true;
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        return private_ip(ip);
    }
    (host, 0)
        .to_socket_addrs()
        .ok()
        .into_iter()
        .flatten()
        .any(|addr| private_ip(addr.ip()))
}

fn private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_loopback() || v.is_private() || v.is_link_local(),
        IpAddr::V6(v) => v.is_loopback() || (v.segments()[0] & 0xfe00) == 0xfc00,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_not_sent_over_plain_http_to_the_internet() {
        assert!(check_base("https://api.openai.com/v1", true).is_ok());
        assert!(check_base("http://127.0.0.1:11434/v1", true).is_ok());
        assert!(check_base("http://localhost:1234/v1", false).is_ok());
        assert!(check_base("http://example.com/v1", true).is_err());
        assert!(check_base("ftp://example.com", true).is_err());
    }

    #[test]
    fn a_connection_is_saved_without_its_key() {
        let dir = tempfile::tempdir().unwrap();
        let keys = dir.path().join("keys.json");
        // SAFETY: this test owns the process for the length of the check.
        unsafe { std::env::set_var("NOZZLE_KEY_FILE", &keys) };
        let saved = put(
            dir.path(),
            ConnectionDraft {
                id: None,
                name: "Local".into(),
                preset: "custom".into(),
                protocol: Protocol::Openai,
                base: "http://127.0.0.1:9/v1".into(),
                needs_key: true,
                key: Some("secret-token".into()),
            },
        )
        .unwrap();
        assert!(saved.has_key);
        let text = fs::read_to_string(dir.path().join("models.json")).unwrap();
        assert!(!text.contains("secret-token"));
        assert_eq!(keys::load(&saved.id).unwrap().as_deref(), Some("secret-token"));
        unsafe { std::env::remove_var("NOZZLE_KEY_FILE") };
    }
}
