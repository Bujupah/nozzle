use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const SERVICE: &str = "app.nozzle.desktop";

/// Saves an API key. The key is never written into Nozzle's own files unless
/// `NOZZLE_KEY_FILE` asks for that, which the command line and the browser preview use.
pub fn save(id: &str, key: &str) -> Result<(), String> {
    if key.trim().is_empty() {
        return forget(id);
    }
    if let Some(path) = key_file() {
        return write_file(&path, id, Some(key.trim()));
    }
    entry(id)?
        .set_password(key.trim())
        .map_err(|_| "The API key could not be saved in the system keychain.".into())
}

pub fn load(id: &str) -> Result<Option<String>, String> {
    if let Some(path) = key_file() {
        return Ok(read_file(&path)?.remove(id));
    }
    match entry(id)?.get_password() {
        Ok(key) => Ok(Some(key)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err("The API key could not be read from the system keychain.".into()),
    }
}

pub fn forget(id: &str) -> Result<(), String> {
    if let Some(path) = key_file() {
        return write_file(&path, id, None);
    }
    match entry(id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err("The API key could not be removed from the system keychain.".into()),
    }
}

pub fn has(id: &str) -> bool {
    load(id).ok().flatten().is_some_and(|key| !key.is_empty())
}

fn key_file() -> Option<PathBuf> {
    env::var_os("NOZZLE_KEY_FILE").map(PathBuf::from)
}

fn entry(id: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, id)
        .map_err(|_| "The system keychain is not available.".into())
}

fn read_file(path: &Path) -> Result<BTreeMap<String, String>, String> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|_| "The key file is damaged.".into()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(_) => Err("The key file could not be read.".into()),
    }
}

fn write_file(path: &Path, id: &str, key: Option<&str>) -> Result<(), String> {
    let mut keys = read_file(path)?;
    match key {
        Some(key) => {
            keys.insert(id.to_string(), key.to_string());
        }
        None => {
            keys.remove(id);
        }
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|_| "The key file could not be saved.".to_string())?;
    }
    let text = serde_json::to_string_pretty(&keys).map_err(|_| "The key file could not be saved.")?;
    fs::write(path, text).map_err(|_| "The key file could not be saved.".to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_file_keeps_keys_apart_and_never_returns_them_in_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("keys.json");
        // Tests share the process environment, so this test uses the file helpers directly.
        write_file(&path, "api:one", Some("secret-one")).unwrap();
        write_file(&path, "api:two", Some("secret-two")).unwrap();
        let keys = read_file(&path).unwrap();
        assert_eq!(keys["api:one"], "secret-one");
        write_file(&path, "api:one", None).unwrap();
        assert!(!read_file(&path).unwrap().contains_key("api:one"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
    }
}
