//! `codehop-companion update [--check]`: check now, and install a newer version.
//!
//! `--check` only reports what the release API offers. Without it, a companion that is running on the configured
//! port is asked to update itself (`POST /api/update` with the extension token, from this PC), so it does the swap
//! and the restart with its own server; without a running companion this command downloads, verifies and swaps the
//! program file itself, and the next start runs the new version. Either way the program file this command was
//! started from, and its checks, are the ones described in [`super`].

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::{Checked, Settings, Updater, VERSION, state};
use crate::config::{self, Config};
use crate::log::Log;
use crate::t;

/// How long `update` waits for the restarted companion to report the new version.
const RESTART_WAIT: Duration = Duration::from_secs(60);
/// How long the running companion may take to check and download before it answers.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20 * 60);

/// The configuration without writing anything (like the doctor): defaults if the file is missing or broken.
fn read_config() -> Config {
    let user = std::fs::read_to_string(config::config_path())
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(t.trim_start_matches('\u{feff}')).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| Value::Object(Default::default()));
    Config::from_user(&user)
}

/// Why asking the running companion did not give an answer.
enum Ask {
    /// It answered with this status (404: a companion without `/api/update`, 401: wrong token).
    Status(u16),
    /// The connection broke (it may be restarting).
    Lost,
}

/// `POST /api/update` with the extension token.
async fn ask_running(host: &str, port: u16, token: &str) -> Result<Value, Ask> {
    let attempt = async {
        let mut s = tokio::net::TcpStream::connect((host, port))
            .await
            .map_err(|_| Ask::Lost)?;
        let req = format!(
            "POST /api/update HTTP/1.1\r\nHost: {host}:{port}\r\nAuthorization: Bearer {token}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        s.write_all(req.as_bytes()).await.map_err(|_| Ask::Lost)?;
        let mut out = Vec::new();
        s.read_to_end(&mut out).await.map_err(|_| Ask::Lost)?;
        let text = String::from_utf8_lossy(&out);
        let (head, body) = text.split_once("\r\n\r\n").ok_or(Ask::Lost)?;
        let status: u16 = head
            .lines()
            .next()
            .and_then(|l| l.split(' ').nth(1))
            .and_then(|s| s.parse().ok())
            .ok_or(Ask::Lost)?;
        if status != 200 {
            return Err(Ask::Status(status));
        }
        serde_json::from_str(body).map_err(|_| Ask::Lost)
    };
    tokio::time::timeout(REQUEST_TIMEOUT, attempt)
        .await
        .unwrap_or(Err(Ask::Lost))
}

/// Waits until the companion on the port reports `version`.
async fn wait_for_version(host: &str, port: u16, version: &str) -> bool {
    let deadline = tokio::time::Instant::now() + RESTART_WAIT;
    while tokio::time::Instant::now() < deadline {
        if crate::doctor::health_version(host, port).await.as_deref() == Some(version) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    false
}

fn print_failed(reason: impl std::fmt::Display) -> i32 {
    println!("{}", t!("update.cli.failed", reason = reason));
    1
}

/// Runs the command; returns the exit code.
pub async fn main(check_only: bool) -> i32 {
    println!("{}", t!("update.cli.current", version = VERSION));
    let cfg = read_config();
    let settings = Settings::for_this_install(&cfg, crate::util::now_ms());
    if settings.platform.is_none() {
        return print_failed(super::unavailable_reason());
    }
    let updater = Updater::new(
        settings,
        crate::store::system_clock(),
        Arc::new(|| false),
        Log::quiet(),
    );

    if check_only {
        return match updater.check().await {
            Ok(Checked::UpToDate { latest }) => {
                println!("{}", t!("update.cli.latest", version = latest));
                println!("{}", t!("update.cli.upToDate"));
                0
            }
            Ok(Checked::Available(a)) => {
                println!("{}", t!("update.cli.latest", version = a.version));
                println!("{}", t!("update.cli.available", version = a.version));
                0
            }
            Err(e) => print_failed(e),
        };
    }

    let host = crate::doctor::probe_host(&cfg.host());
    if let Some(port) = cfg.port() {
        if let Some(running) = crate::doctor::health_version(&host, port).await {
            println!(
                "{}",
                t!("update.cli.running", version = running, port = port)
            );
            return via_running(&host, port, &cfg.extension_token(), &running).await;
        }
    }
    locally(&updater).await
}

/// The running companion updates itself.
async fn via_running(host: &str, port: u16, token: &str, running: &str) -> i32 {
    let reply = match ask_running(host, port, token).await {
        Ok(v) => v,
        Err(Ask::Status(404)) => {
            println!("{}", t!("update.cli.oldCompanion"));
            return 1;
        }
        Err(Ask::Status(status)) => return print_failed(format!("HTTP {status}")),
        Err(Ask::Lost) => {
            // The answer can be lost when the companion closes its server for the restart
            if wait_for_changed(host, port, running).await {
                return 0;
            }
            return print_failed(t!("update.cli.noAnswer"));
        }
    };
    let latest = reply
        .get("latest")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let reason = reply
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    match reply.get("result").and_then(Value::as_str).unwrap_or("") {
        "current" => {
            println!("{}", t!("update.cli.latest", version = latest));
            println!("{}", t!("update.cli.upToDate"));
            0
        }
        "postponed" => {
            println!("{}", t!("update.cli.postponed", version = latest));
            0
        }
        "installing" => {
            println!("{}", t!("update.cli.installing", version = latest));
            if wait_for_version(host, port, &latest).await {
                println!("{}", t!("update.cli.done", version = latest));
                0
            } else {
                println!(
                    "{}",
                    t!(
                        "update.cli.notRestarted",
                        version = latest,
                        seconds = RESTART_WAIT.as_secs()
                    )
                );
                1
            }
        }
        _ => print_failed(reason),
    }
}

/// After a lost answer: true once the port reports another version than `running`.
async fn wait_for_changed(host: &str, port: u16, running: &str) -> bool {
    let deadline = tokio::time::Instant::now() + RESTART_WAIT;
    while tokio::time::Instant::now() < deadline {
        if let Some(v) = crate::doctor::health_version(host, port).await {
            if v != running {
                println!("{}", t!("update.cli.done", version = v));
                return true;
            }
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    false
}

/// No companion is running: download, verify and swap here; the next start runs the new version.
async fn locally(updater: &Updater) -> i32 {
    let a = match updater.check().await {
        Ok(Checked::UpToDate { latest }) => {
            println!("{}", t!("update.cli.latest", version = latest));
            println!("{}", t!("update.cli.upToDate"));
            return 0;
        }
        Ok(Checked::Available(a)) => a,
        Err(e) => return print_failed(e),
    };
    let Some(paths) = updater.settings().paths.clone() else {
        return print_failed(super::Failure::Unavailable(
            "the program's location is unknown".into(),
        ));
    };
    if !super::swap::dir_writable(paths.dir()) {
        return print_failed(super::Failure::NoWriteAccess(
            paths.dir().display().to_string(),
        ));
    }
    println!(
        "{}",
        t!(
            "update.cli.downloading",
            version = a.version,
            name = a.entry.name,
            size = a.entry.size
        )
    );
    if let Err(e) = updater.download(&a).await {
        return print_failed(e);
    }
    println!("{}", t!("update.cli.verified"));
    if let Err(e) = updater.install_files(&a.entry) {
        return print_failed(e);
    }
    let path = &updater.settings().state_path;
    let mut st = state::load(path);
    let now = crate::util::now_ms();
    st.last_check = now;
    st.latest = Some(a.version.clone());
    st.installed = Some(a.version.clone());
    st.installed_at = now;
    st.error = None;
    st.failures = 0;
    st.pending = None;
    st.rolled_back = None;
    let _ = state::save(path, &st);
    println!(
        "{}",
        t!(
            "update.cli.installedFiles",
            version = a.version,
            path = paths.exe.display()
        )
    );
    0
}
