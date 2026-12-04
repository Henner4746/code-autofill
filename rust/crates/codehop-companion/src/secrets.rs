//! Secrets (Gmail app password, Microsoft sign-in) encrypted with Windows DPAPI: only this Windows user account
//! can read them back. Same files and format as the Node.js companion (see [`crate::dpapi`]).

use std::io;
use std::path::PathBuf;

use serde_json::{Map, Value};

pub const SECRETS_FILE: &str = "secrets.bin";
pub const MSAL_CACHE_FILE: &str = "msal-cache.bin";

pub fn path(file: &str) -> PathBuf {
    crate::config::data_dir().join(file)
}

/// Decrypts a file of the data directory. `Ok(None)` when the file is missing or empty (as msal-node-extensions'
/// `load()` returns null for an empty file).
pub fn read_file(file: &str) -> io::Result<Option<String>> {
    let data = match std::fs::read(path(file)) {
        Ok(d) => d,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if data.is_empty() {
        return Ok(None);
    }
    let plain = crate::dpapi::unprotect(&data)?;
    String::from_utf8(plain)
        .map(Some)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "decrypted data is not UTF-8"))
}

/// Encrypts `text` into a file of the data directory (written to a temporary file first, then renamed).
pub fn write_file(file: &str, text: &str) -> io::Result<()> {
    let target = path(file);
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let enc = crate::dpapi::protect(text.as_bytes())?;
    let tmp = target.with_extension(format!("tmp-{}", crate::util::random_token(6)));
    std::fs::write(&tmp, enc)?;
    std::fs::rename(&tmp, &target).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// The stored secrets object (`{}` when there is none).
pub fn read_secrets() -> io::Result<Map<String, Value>> {
    match read_file(SECRETS_FILE)? {
        None => Ok(Map::new()),
        Some(text) => match serde_json::from_str::<Value>(&text) {
            Ok(Value::Object(m)) => Ok(m),
            Ok(_) => Ok(Map::new()),
            Err(e) => Err(io::Error::new(io::ErrorKind::InvalidData, e.to_string())),
        },
    }
}

/// Merges `patch` into the stored secrets, as secrets.js `writeSecrets()`.
pub fn write_secrets(patch: Map<String, Value>) -> io::Result<()> {
    let mut cur = read_secrets().unwrap_or_default();
    cur.extend(patch);
    write_file(SECRETS_FILE, &Value::Object(cur).to_string())
}

/// The Gmail app password, if one is stored.
pub fn gmail_app_password(secrets: &Map<String, Value>) -> Option<String> {
    match secrets.get("gmailAppPassword") {
        Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}
