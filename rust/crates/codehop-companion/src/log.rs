//! The companion's log: one line per event with the local time in front, info to stdout, warnings and errors to
//! stderr (or all of it to a log file). Nothing logged may carry a full code, a subject or message text: codes
//! go through [`redact_code`].

use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Info,
    Warn,
    Error,
}

type Sink = dyn Fn(Level, &str) + Send + Sync;

/// A cheap, cloneable logger.
#[derive(Clone)]
pub struct Log {
    sink: Arc<Sink>,
}

impl std::fmt::Debug for Log {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Log")
    }
}

impl Log {
    pub fn new(sink: impl Fn(Level, &str) + Send + Sync + 'static) -> Log {
        Log {
            sink: Arc::new(sink),
        }
    }

    /// Console output with a `HH:MM:SS` prefix: info on stdout, warnings and errors on stderr.
    pub fn console() -> Log {
        Log::new(|level, line| {
            let line = format!("{} {line}\n", crate::i18n::time_stamp());
            let _ = match level {
                Level::Info => std::io::stdout().lock().write_all(line.as_bytes()),
                Level::Warn | Level::Error => std::io::stderr().lock().write_all(line.as_bytes()),
            };
        })
    }

    /// Appends to a log file (UTF-8). A file over 5 MB is first moved to `<file>.1`, as run-hidden.ps1 did.
    pub fn file(path: &Path) -> std::io::Result<Log> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        if std::fs::metadata(path).is_ok_and(|m| m.len() > 5 * 1024 * 1024) {
            let mut old = path.as_os_str().to_owned();
            old.push(".1");
            let _ = std::fs::rename(path, old);
        }
        let file = Mutex::new(
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)?,
        );
        Ok(Log::new(move |_level, line| {
            if let Ok(mut f) = file.lock() {
                let _ = f.write_all(format!("{} {line}\r\n", crate::i18n::time_stamp()).as_bytes());
            }
        }))
    }

    /// Discards everything (tests).
    pub fn quiet() -> Log {
        Log::new(|_, _| {})
    }

    /// Records every line (tests).
    pub fn capture() -> (Log, Arc<Mutex<Vec<String>>>) {
        let lines = Arc::new(Mutex::new(Vec::new()));
        let l = lines.clone();
        (
            Log::new(move |level, line| {
                l.lock().unwrap().push(format!("{level:?} {line}"));
            }),
            lines,
        )
    }

    pub fn info(&self, line: impl AsRef<str>) {
        (self.sink)(Level::Info, line.as_ref());
    }

    pub fn warn(&self, line: impl AsRef<str>) {
        (self.sink)(Level::Warn, line.as_ref());
    }

    pub fn error(&self, line: impl AsRef<str>) {
        (self.sink)(Level::Error, line.as_ref());
    }
}

/// For logs only: the first 2 characters of a code plus a fixed mask, so neither the code nor its length shows.
pub fn redact_code(code: &str) -> String {
    let head: String = code.chars().take(2).collect();
    format!("{head}••••")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redact_keeps_two_characters() {
        assert_eq!(redact_code("483920"), "48••••");
        assert_eq!(redact_code("AB12CD34"), "AB••••");
        assert_eq!(redact_code(""), "••••");
    }

    #[test]
    fn capture_records_levels() {
        let (log, lines) = Log::capture();
        log.info("a");
        log.warn("b");
        log.error("c");
        assert_eq!(*lines.lock().unwrap(), ["Info a", "Warn b", "Error c"]);
    }
}
