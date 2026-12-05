//! Configuration (`~/.code-autofill/config.json`), the same file and format as the Node.js companion.
//!
//! The file is kept as JSON with the defaults merged in, so keys this program does not know survive a save.

use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

/// The data directory: `CODE_AUTOFILL_HOME`, else `%USERPROFILE%\.code-autofill`.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("CODE_AUTOFILL_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(dir);
    }
    home_dir().join(".code-autofill")
}

pub fn home_dir() -> PathBuf {
    for var in ["USERPROFILE", "HOME"] {
        if let Some(v) = std::env::var_os(var).filter(|v| !v.is_empty()) {
            return PathBuf::from(v);
        }
    }
    PathBuf::from(".")
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

pub fn defaults() -> Value {
    json!({
        "port": 47823,
        // 127.0.0.1 = this PC only. For the phone app on the LAN: "0.0.0.0" (access only with a token).
        "host": "0.0.0.0",
        "tokens": { "extension": "", "phone": "" },
        "gmail": { "enabled": false, "user": "", "appPassword": "" },
        "outlook": { "enabled": false, "clientId": "", "pollSeconds": 20 },
        // How long, and how often, the mailboxes are polled fast after a "nudge" (OTP field opened)
        "burst": { "seconds": 120, "intervalSeconds": 3 },
    })
}

/// `deepMerge` of config.js: objects are merged key by key, anything else is replaced.
pub fn deep_merge(base: &Value, extra: &Value) -> Value {
    let (Value::Object(b), Value::Object(e)) = (base, extra) else {
        return extra.clone();
    };
    let mut out = b.clone();
    for (k, v) in e {
        let merged = match (out.get(k), v) {
            (Some(bv @ Value::Object(_)), Value::Object(_)) => deep_merge(bv, v),
            _ => v.clone(),
        };
        out.insert(k.clone(), merged);
    }
    Value::Object(out)
}

/// JavaScript truthiness of a JSON value.
pub fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// A value as JavaScript's `String(v)` would print it, for string settings.
fn js_string(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(other) => other.to_string(),
    }
}

fn number(v: Option<&Value>, default: f64) -> f64 {
    match v {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(default),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(default),
        _ => default,
    }
}

/// The merged configuration.
#[derive(Clone, Debug)]
pub struct Config {
    pub value: Value,
}

impl Config {
    /// Defaults with `user` merged in (no file access).
    pub fn from_user(user: &Value) -> Config {
        Config {
            value: deep_merge(&defaults(), user),
        }
    }

    fn get(&self, path: &[&str]) -> Option<&Value> {
        let mut v = &self.value;
        for p in path {
            v = v.get(p)?;
        }
        Some(v)
    }

    fn set(&mut self, path: &[&str], value: Value) {
        let mut v = &mut self.value;
        for p in &path[..path.len() - 1] {
            if !v.get(*p).is_some_and(Value::is_object) {
                v[*p] = Value::Object(Map::new());
            }
            v = v.get_mut(*p).expect("object just ensured");
        }
        v[path[path.len() - 1]] = value;
    }

    /// The port as configured: `None` when it is not an integer from 1 to 65535.
    pub fn port(&self) -> Option<u16> {
        // Number.isInteger: 47823 and 47823.0 are both whole numbers
        let n = self.get(&["port"])?.as_f64()?;
        (n.fract() == 0.0 && (1.0..=65535.0).contains(&n)).then_some(n as u16)
    }

    /// The raw port value for messages.
    pub fn port_text(&self) -> String {
        js_string(self.get(&["port"]))
    }

    pub fn host(&self) -> String {
        js_string(self.get(&["host"]))
    }

    pub fn set_host(&mut self, host: &str) {
        self.set(&["host"], Value::String(host.to_string()));
    }

    pub fn extension_token(&self) -> String {
        js_string(self.get(&["tokens", "extension"]))
    }

    pub fn phone_token(&self) -> String {
        js_string(self.get(&["tokens", "phone"]))
    }

    pub fn sms_hmac_secret(&self) -> Option<String> {
        let v = self.get(&["smsHmacSecret"]);
        truthy(v).then(|| js_string(v))
    }

    pub fn gmail_enabled(&self) -> bool {
        truthy(self.get(&["gmail", "enabled"]))
    }

    pub fn gmail_user(&self) -> String {
        js_string(self.get(&["gmail", "user"]))
    }

    pub fn set_gmail(&mut self, user: &str) {
        self.set(&["gmail", "enabled"], Value::Bool(true));
        self.set(&["gmail", "user"], Value::String(user.to_string()));
    }

    pub fn outlook_enabled(&self) -> bool {
        truthy(self.get(&["outlook", "enabled"]))
    }

    pub fn outlook_client_id(&self) -> String {
        js_string(self.get(&["outlook", "clientId"]))
    }

    pub fn set_outlook(&mut self, client_id: &str) {
        self.set(&["outlook", "enabled"], Value::Bool(true));
        self.set(
            &["outlook", "clientId"],
            Value::String(client_id.to_string()),
        );
    }

    pub fn outlook_poll_seconds(&self) -> f64 {
        number(self.get(&["outlook", "pollSeconds"]), 20.0)
    }

    pub fn burst_seconds(&self) -> f64 {
        number(self.get(&["burst", "seconds"]), 120.0)
    }

    pub fn burst_interval_seconds(&self) -> f64 {
        number(self.get(&["burst", "intervalSeconds"]), 3.0)
    }

    /// `autoUpdate`: automatic updates from GitHub releases. On unless set to `false` (or another falsy value); the
    /// key is not part of the defaults, so config.json only carries it when the user adds it.
    pub fn auto_update(&self) -> bool {
        match self.get(&["autoUpdate"]) {
            None | Some(Value::Null) => true,
            v => truthy(v),
        }
    }

    /// Fills missing tokens with 24 random bytes in base64url (32 characters). Returns true if one was created.
    pub fn ensure_tokens(&mut self) -> bool {
        let mut changed = false;
        for k in ["extension", "phone"] {
            if !truthy(self.get(&["tokens", k])) {
                self.set(&["tokens", k], Value::String(crate::util::random_token(24)));
                changed = true;
            }
        }
        changed
    }

    pub fn to_json_pretty(&self) -> String {
        serde_json::to_string_pretty(&self.value).unwrap_or_else(|_| "{}".to_string())
    }
}

/// Loads the configuration like config.js `load()`: creates the data directory, merges the defaults, creates missing
/// tokens and writes the file back when it was missing or a token was created.
pub fn load() -> io::Result<Config> {
    load_from(&config_path())
}

pub fn load_from(path: &Path) -> io::Result<Config> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let existed = path.exists();
    let user: Value = if existed {
        let text = std::fs::read_to_string(path)?;
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{}: {e}", path.display()),
            )
        })?
    } else {
        Value::Object(Map::new())
    };
    let mut cfg = Config::from_user(&user);
    let changed = cfg.ensure_tokens() || !existed;
    if changed {
        save_to(&cfg, path)?;
    }
    Ok(cfg)
}

pub fn save(cfg: &Config) -> io::Result<()> {
    save_to(cfg, &config_path())
}

pub fn save_to(cfg: &Config, path: &Path) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, cfg.to_json_pretty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_keeps_unknown_keys_and_order() {
        let cfg = Config::from_user(
            &json!({ "host": "127.0.0.1", "gmail": { "user": "a@b.c", "x": 1 }, "extra": [1] }),
        );
        assert_eq!(cfg.port(), Some(47823));
        assert_eq!(cfg.host(), "127.0.0.1");
        assert_eq!(cfg.gmail_user(), "a@b.c");
        assert!(!cfg.gmail_enabled());
        assert_eq!(cfg.value["gmail"]["x"], 1);
        assert_eq!(cfg.value["extra"], json!([1]));
        let keys: Vec<&String> = cfg.value.as_object().unwrap().keys().collect();
        assert_eq!(
            keys,
            [
                "port", "host", "tokens", "gmail", "outlook", "burst", "extra"
            ]
        );
        assert_eq!(cfg.outlook_poll_seconds(), 20.0);
        assert_eq!(cfg.burst_interval_seconds(), 3.0);
    }

    #[test]
    fn ports() {
        assert_eq!(Config::from_user(&json!({ "port": "80a" })).port(), None);
        assert_eq!(Config::from_user(&json!({ "port": 70000 })).port(), None);
        assert_eq!(Config::from_user(&json!({ "port": 0 })).port(), None);
        assert_eq!(Config::from_user(&json!({ "port": 1.5 })).port(), None);
        assert_eq!(
            Config::from_user(&json!({ "port": 47899 })).port(),
            Some(47899)
        );
    }

    #[test]
    fn load_creates_tokens_and_file() {
        let dir =
            std::env::temp_dir().join(format!("codehop-config-{}", crate::util::random_token(6)));
        let path = dir.join("config.json");
        let cfg = load_from(&path).unwrap();
        assert_eq!(cfg.extension_token().len(), 32);
        assert_eq!(cfg.phone_token().len(), 32);
        assert_ne!(cfg.extension_token(), cfg.phone_token());
        let again = load_from(&path).unwrap();
        assert_eq!(again.extension_token(), cfg.extension_token());
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("{\n  \"port\": 47823,"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn auto_update_defaults_to_on() {
        assert!(Config::from_user(&json!({})).auto_update());
        assert!(Config::from_user(&json!({ "autoUpdate": true })).auto_update());
        assert!(Config::from_user(&json!({ "autoUpdate": null })).auto_update());
        assert!(!Config::from_user(&json!({ "autoUpdate": false })).auto_update());
        assert!(!Config::from_user(&json!({ "autoUpdate": 0 })).auto_update());
        assert!(defaults().get("autoUpdate").is_none());
    }

    #[test]
    fn hmac_secret_only_when_truthy() {
        assert_eq!(Config::from_user(&json!({})).sms_hmac_secret(), None);
        assert_eq!(
            Config::from_user(&json!({ "smsHmacSecret": "" })).sms_hmac_secret(),
            None
        );
        assert_eq!(
            Config::from_user(&json!({ "smsHmacSecret": "s3cret" }))
                .sms_hmac_secret()
                .as_deref(),
            Some("s3cret")
        );
    }
}
