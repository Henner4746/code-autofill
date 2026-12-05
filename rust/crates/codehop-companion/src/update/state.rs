//! The updater's memory between runs: `update-state.json` in the data directory, next to `config.json`.
//!
//! It holds times, versions and an English reason for the last failure; never a token, a code or anything from the
//! mailboxes. A missing or unreadable file is the same as "never checked".

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// File name in the data directory.
pub const FILE: &str = "update-state.json";

/// What the last update checks found.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct State {
    /// When the last check against the release API finished, successful or not (epoch ms); 0 = never.
    pub last_check: i64,
    /// The release version the last successful check saw.
    pub latest: Option<String>,
    /// Why the last check or install failed (English, no secrets); `None` after a successful one.
    pub error: Option<String>,
    /// No automatic check before this time (epoch ms): set by a rate limit of the release API.
    pub not_before: i64,
    /// Failed checks in a row, for the retry backoff.
    pub failures: u32,
    /// A downloaded and verified version that waits until no code is waiting.
    pub pending: Option<String>,
    /// A version whose new process did not come up and was rolled back. It is not installed automatically again;
    /// `codehop-companion update` still tries it.
    pub rolled_back: Option<String>,
    /// The version the last update installed, and when (epoch ms).
    pub installed: Option<String>,
    pub installed_at: i64,
}

/// `<data dir>\update-state.json`.
pub fn path() -> PathBuf {
    crate::config::data_dir().join(FILE)
}

/// Parses the file's text; anything unreadable is the default state.
pub fn parse(text: &str) -> State {
    serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_default()
}

/// Reads the state; a missing or broken file is the default state.
pub fn load(path: &Path) -> State {
    std::fs::read_to_string(path)
        .map(|t| parse(&t))
        .unwrap_or_default()
}

/// Writes the state through a temporary file and a rename, so a crash never leaves half a file.
pub fn save(path: &Path, state: &State) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let text = serde_json::to_string_pretty(state).map_err(io::Error::other)?;
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_defaults() {
        let dir = std::env::temp_dir().join(format!(
            "codehop-update-state-{}",
            crate::util::random_token(6)
        ));
        let p = dir.join(FILE);
        assert_eq!(load(&p), State::default());
        let s = State {
            last_check: 5,
            latest: Some("2.0.1".into()),
            error: Some("x".into()),
            failures: 2,
            ..State::default()
        };
        save(&p, &s).unwrap();
        assert_eq!(load(&p), s);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("\"lastCheck\": 5"), "{text}");
        std::fs::write(&p, "not json").unwrap();
        assert_eq!(load(&p), State::default());
        assert_eq!(
            parse("{\"latest\":\"2.0.2\",\"unknown\":1}")
                .latest
                .as_deref(),
            Some("2.0.2")
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
