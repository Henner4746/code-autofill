//! `codehop-companion doctor`: read-only self-check of the companion (port of companion/src/doctor.js). One line
//! per check, "OK", "WARN" or "FAIL", with a fix hint under every line that is not OK. Exits 1 when any check fails.
//!
//! The doctor changes nothing: it creates no file, writes no config, generates no token, signs in nowhere and
//! refreshes no token. It never prints a token, password or other secret (at most "present"). It works while the
//! companion runs: the port check only asks GET /health.
//!
//! The Node.js version check of the original is replaced by the companion's own version.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::config::{self, Config};
use crate::names::{
    APP_NAME, FIREWALL_RULE, LEGACY_FIREWALL_RULE, LEGACY_TASK_NAME, TASK_NAME, is_client_id,
};
use crate::t;

pub const GMAIL_HOST: &str = "imap.gmail.com";
pub const GRAPH_HOST: &str = "graph.microsoft.com";
const TIMEOUT: Duration = Duration::from_secs(4);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ok,
    Warn,
    Fail,
}

impl Status {
    pub fn word(self) -> &'static str {
        match self {
            Status::Ok => "OK",
            Status::Warn => "WARN",
            Status::Fail => "FAIL",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    pub status: Status,
    pub text: String,
    pub hint: Option<String>,
}

fn ok(text: String) -> Check {
    Check {
        status: Status::Ok,
        text,
        hint: None,
    }
}

fn warn(text: String, hint: Option<String>) -> Check {
    Check {
        status: Status::Warn,
        text,
        hint,
    }
}

fn fail(text: String, hint: Option<String>) -> Check {
    Check {
        status: Status::Fail,
        text,
        hint,
    }
}

// ---- pure helpers ---------------------------------------------------------------------------------------------

/// One check as printed: status word padded to one column, the hint indented below it.
pub fn format_result(r: &Check) -> String {
    let head = format!("{:<4}  {}", r.status.word(), r.text);
    match &r.hint {
        Some(h) if r.status != Status::Ok => {
            format!("{head}\n      {}", t!("doctor.hint", hint = h))
        }
        _ => head,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Summary {
    pub ok: usize,
    pub warn: usize,
    pub fail: usize,
    pub exit_code: i32,
}

/// Counts per status; exit code 1 when any check failed.
pub fn summarize(results: &[Check]) -> Summary {
    let count = |s| results.iter().filter(|r| r.status == s).count();
    let fail = count(Status::Fail);
    Summary {
        ok: count(Status::Ok),
        warn: count(Status::Warn),
        fail,
        exit_code: i32::from(fail > 0),
    }
}

pub fn format_report(results: &[Check]) -> String {
    let s = summarize(results);
    let mut lines = vec![t!("doctor.title", app = APP_NAME), String::new()];
    lines.extend(results.iter().map(format_result));
    lines.push(String::new());
    lines.push(t!(
        "doctor.summary",
        ok = s.ok,
        warn = s.warn,
        fail = s.fail
    ));
    lines.join("\n")
}

pub fn check_version(version: &str) -> Check {
    ok(t!("doctor.version.ok", version = version))
}

/// Parses config.json text the way the companion does (defaults merged in), without writing anything back.
pub fn check_config(raw: Option<&str>, file: &str) -> (Option<Config>, Check) {
    let Some(raw) = raw else {
        return (
            None,
            fail(
                t!("doctor.config.missing", path = file),
                Some(t!("doctor.config.missingHint")),
            ),
        );
    };
    let invalid = || {
        (
            None,
            fail(
                t!("doctor.config.invalid", path = file),
                Some(t!("doctor.config.invalidHint")),
            ),
        )
    };
    let user: Value = match serde_json::from_str(raw.trim_start_matches('\u{feff}')) {
        Ok(v @ Value::Object(_)) => v,
        _ => return invalid(),
    };
    let cfg = Config::from_user(&user);
    if cfg.port().is_none() {
        return (
            None,
            fail(
                t!("doctor.config.badPort", port = cfg.port_text()),
                Some(t!("doctor.config.badPortHint")),
            ),
        );
    }
    (Some(cfg), ok(t!("doctor.config.ok", path = file)))
}

/// Presence only: a token value is never part of a result.
pub fn check_tokens(cfg: &Config) -> [Check; 2] {
    [
        if cfg.extension_token().is_empty() {
            fail(
                t!("doctor.token.extensionMissing"),
                Some(t!("doctor.token.hint")),
            )
        } else {
            ok(t!("doctor.token.extensionOk"))
        },
        if cfg.phone_token().is_empty() {
            warn(
                t!("doctor.token.phoneMissing"),
                Some(t!("doctor.token.hint")),
            )
        } else {
            ok(t!("doctor.token.phoneOk"))
        },
    ]
}

fn is_loopback_host(host: &str) -> bool {
    ["127.0.0.1", "localhost", "::1"].contains(&host.to_lowercase().as_str())
}

/// Address /health is asked on: a wildcard bind is reachable on loopback.
pub fn probe_host(host: &str) -> String {
    if ["0.0.0.0", "::", ""].contains(&host) {
        "127.0.0.1".into()
    } else {
        host.into()
    }
}

/// Local addresses that listen on `port`, from `netstat -an` output. A listening TCP socket has the foreign address
/// "0.0.0.0:0" or "[::]:0"; the state column is localized ("LISTENING", "ABHÖREN") and is therefore not read.
pub fn listening_addresses(netstat: &str, port: u16) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in netstat.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 3 || !cols[0].eq_ignore_ascii_case("TCP") {
            continue;
        }
        let (local, foreign) = (cols[1], cols[2]);
        if !["0.0.0.0:0", "[::]:0", "*:*"].contains(&foreign) {
            continue;
        }
        let Some(i) = local.rfind(':') else {
            continue;
        };
        if local[i + 1..] != port.to_string() {
            continue;
        }
        let addr = local[..i]
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_string();
        if !out.contains(&addr) {
            out.push(addr);
        }
    }
    out
}

/// Does a listening address match the configured host? 0.0.0.0 and :: both mean "every interface".
pub fn bind_matches(addresses: &[String], host: &str) -> bool {
    let want = if host.is_empty() { "0.0.0.0" } else { host };
    let has = |a: &str| addresses.iter().any(|x| x == a);
    match want {
        "0.0.0.0" | "::" => has("0.0.0.0") || has("::"),
        "localhost" => has("127.0.0.1") || has("::1"),
        _ => has(want),
    }
}

// ---- probes (replaced by fakes in the tests) ---------------------------------------------------------------

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// What the doctor looks at on the system.
pub trait Probes: Sync {
    fn windows(&self) -> bool;
    fn version(&self) -> String;
    fn read_config(&self) -> std::io::Result<Option<String>>;
    /// DPAPI decryption of a file of the data directory, read-only. None if the file is missing; "" if it is empty.
    fn decrypt_file(&self, file: &str) -> std::io::Result<Option<String>>;
    fn health<'a>(&'a self, host: &'a str, port: u16) -> BoxFuture<'a, bool>;
    fn netstat(&self) -> BoxFuture<'_, std::io::Result<String>>;
    fn task_exists<'a>(&'a self, name: &'a str) -> BoxFuture<'a, bool>;
    /// (count, enabled) of the firewall rules with this display name, or None when the query failed.
    fn firewall_rule<'a>(&'a self, name: &'a str) -> BoxFuture<'a, Option<(u32, u32)>>;
    fn imap_reachable<'a>(&'a self, host: &'a str) -> BoxFuture<'a, bool>;
    fn tls_reachable<'a>(&'a self, host: &'a str) -> BoxFuture<'a, bool>;
    /// The text of `update-state.json`, None if there is none.
    fn update_state(&self) -> Option<String>;
}

/// The real system.
pub struct SystemProbes;

async fn command_output(program: &str, args: &[&str]) -> Option<(i32, String)> {
    let mut cmd = tokio::process::Command::new(program);
    cmd.args(args).kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let out = tokio::time::timeout(Duration::from_secs(15), cmd.output())
        .await
        .ok()?
        .ok()?;
    Some((
        out.status.code().unwrap_or(1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    ))
}

/// GET /health on host:port: true for 200 with `{"ok":true}`.
pub async fn health(host: &str, port: u16) -> bool {
    health_json(host, port)
        .await
        .is_some_and(|v| v.get("ok") == Some(&Value::Bool(true)))
}

/// The version a companion on host:port reports in `GET /health` (`None` if nothing answers, or a companion
/// before 2.0 that reports none).
pub async fn health_version(host: &str, port: u16) -> Option<String> {
    let v = health_json(host, port).await?;
    if v.get("ok") != Some(&Value::Bool(true)) {
        return None;
    }
    v.get("version").and_then(Value::as_str).map(str::to_string)
}

/// The JSON body of a 200 answer to GET /health.
async fn health_json(host: &str, port: u16) -> Option<Value> {
    let attempt = async {
        let mut s = tokio::net::TcpStream::connect((host, port)).await.ok()?;
        s.write_all(
            format!("GET /health HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        )
        .await
        .ok()?;
        let mut out = Vec::new();
        s.read_to_end(&mut out).await.ok()?;
        let text = String::from_utf8_lossy(&out);
        let (head, body) = text.split_once("\r\n\r\n")?;
        if head.lines().next()?.split(' ').nth(1)? != "200" {
            return None;
        }
        serde_json::from_str::<Value>(body).ok()
    };
    tokio::time::timeout(TIMEOUT, attempt).await.ok().flatten()
}

/// Waits for the IMAP greeting on a connected stream: true for "* OK", false for anything else, a timeout, an
/// error or a close without a greeting.
pub async fn imap_greeting<S: tokio::io::AsyncRead + Unpin>(mut s: S) -> bool {
    let mut buf = [0u8; 512];
    match tokio::time::timeout(TIMEOUT, s.read(&mut buf)).await {
        Ok(Ok(n)) if n > 0 => {
            let text = String::from_utf8_lossy(&buf[..n]);
            text.len() >= 4 && text[..4].eq_ignore_ascii_case("* OK")
        }
        _ => false,
    }
}

impl Probes for SystemProbes {
    fn windows(&self) -> bool {
        cfg!(windows)
    }

    fn version(&self) -> String {
        env!("CARGO_PKG_VERSION").to_string()
    }

    fn read_config(&self) -> std::io::Result<Option<String>> {
        match std::fs::read_to_string(config::config_path()) {
            Ok(s) => Ok(Some(s)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn decrypt_file(&self, file: &str) -> std::io::Result<Option<String>> {
        let data = match std::fs::read(crate::secrets::path(file)) {
            Ok(d) => d,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        if data.is_empty() {
            return Ok(Some(String::new()));
        }
        let plain = crate::dpapi::unprotect(&data)?;
        Ok(Some(String::from_utf8_lossy(&plain).into_owned()))
    }

    fn health<'a>(&'a self, host: &'a str, port: u16) -> BoxFuture<'a, bool> {
        Box::pin(health(host, port))
    }

    fn netstat(&self) -> BoxFuture<'_, std::io::Result<String>> {
        Box::pin(async {
            command_output("netstat.exe", &["-an"])
                .await
                .map(|(_, out)| out)
                .ok_or_else(|| std::io::Error::other("netstat failed"))
        })
    }

    fn task_exists<'a>(&'a self, name: &'a str) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            command_output("schtasks.exe", &["/Query", "/TN", name])
                .await
                .is_some_and(|(code, _)| code == 0)
        })
    }

    fn firewall_rule<'a>(&'a self, name: &'a str) -> BoxFuture<'a, Option<(u32, u32)>> {
        Box::pin(async move {
            if !name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || " _.-".contains(c))
            {
                return None;
            }
            let ps = format!(
                "$r = @(Get-NetFirewallRule -DisplayName '{name}' -ErrorAction SilentlyContinue); [pscustomobject]@{{ count = $r.Count; enabled = @($r | Where-Object {{ [string]$_.Enabled -eq 'True' }}).Count }} | ConvertTo-Json -Compress"
            );
            let (code, out) = command_output(
                "powershell.exe",
                &[
                    "-NoProfile",
                    "-NonInteractive",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-Command",
                    &ps,
                ],
            )
            .await?;
            if code != 0 {
                return None;
            }
            let v: Value = serde_json::from_str(out.trim()).ok()?;
            let n = |k: &str| v.get(k).and_then(Value::as_u64).unwrap_or(0) as u32;
            Some((n("count"), n("enabled")))
        })
    }

    fn imap_reachable<'a>(&'a self, host: &'a str) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            match tokio::time::timeout(TIMEOUT, crate::sources::net::connect_tls(host, 993)).await {
                Ok(Ok(s)) => imap_greeting(s).await,
                _ => false,
            }
        })
    }

    fn tls_reachable<'a>(&'a self, host: &'a str) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            matches!(
                tokio::time::timeout(TIMEOUT, crate::sources::net::connect_tls(host, 443)).await,
                Ok(Ok(_))
            )
        })
    }

    fn update_state(&self) -> Option<String> {
        std::fs::read_to_string(crate::update::state::path()).ok()
    }
}

// ---- checks -------------------------------------------------------------------------------------------------

async fn check_secrets(cfg: &Config, p: &dyn Probes) -> Check {
    if !p.windows() {
        return warn(t!("doctor.windowsOnly", check = "DPAPI"), None);
    }
    let raw = match p.decrypt_file(crate::secrets::SECRETS_FILE) {
        Ok(r) => r,
        Err(_) => {
            return fail(
                t!("doctor.secrets.fail"),
                Some(t!("doctor.secrets.failHint")),
            );
        }
    };
    let Some(raw) = raw else {
        return if cfg.gmail_enabled() {
            fail(t!("doctor.secrets.missing"), Some(t!("doctor.gmail.hint")))
        } else {
            ok(t!("doctor.secrets.none"))
        };
    };
    let text = if raw.is_empty() { "{}" } else { raw.as_str() };
    if serde_json::from_str::<Value>(text).is_err() {
        return fail(
            t!("doctor.secrets.fail"),
            Some(t!("doctor.secrets.failHint")),
        );
    }
    ok(t!("doctor.secrets.ok"))
}

async fn check_gmail(cfg: &Config, p: &dyn Probes) -> Check {
    if !cfg.gmail_enabled() {
        return ok(t!("doctor.gmail.off"));
    }
    let has_password = p
        .decrypt_file(crate::secrets::SECRETS_FILE)
        .ok()
        .flatten()
        .and_then(|raw| {
            serde_json::from_str::<Value>(if raw.is_empty() { "{}" } else { &raw }).ok()
        })
        .is_some_and(|v| crate::config::truthy(v.get("gmailAppPassword")));
    if cfg.gmail_user().is_empty() || !has_password {
        return fail(t!("doctor.gmail.incomplete"), Some(t!("doctor.gmail.hint")));
    }
    if p.imap_reachable(GMAIL_HOST).await {
        ok(t!("doctor.gmail.ok", host = GMAIL_HOST))
    } else {
        fail(
            t!("doctor.unreachable", host = format!("{GMAIL_HOST}:993")),
            Some(t!("doctor.unreachableHint")),
        )
    }
}

async fn check_outlook(cfg: &Config, p: &dyn Probes) -> Check {
    if !cfg.outlook_enabled() {
        return ok(t!("doctor.outlook.off"));
    }
    if !is_client_id(&cfg.outlook_client_id()) {
        return fail(
            t!("doctor.outlook.noClient"),
            Some(t!("doctor.outlook.hint")),
        );
    }
    if p.windows() {
        let cache = p
            .decrypt_file(crate::secrets::MSAL_CACHE_FILE)
            .ok()
            .flatten();
        if !crate::sources::msauth::signed_in(cache.as_deref()) {
            return fail(
                t!("doctor.outlook.notSignedIn"),
                Some(t!("doctor.outlook.hint")),
            );
        }
    }
    if p.tls_reachable(GRAPH_HOST).await {
        ok(t!("doctor.outlook.ok", host = GRAPH_HOST))
    } else {
        fail(
            t!("doctor.unreachable", host = GRAPH_HOST),
            Some(t!("doctor.unreachableHint")),
        )
    }
}

async fn check_port(cfg: &Config, p: &dyn Probes) -> Check {
    let port = cfg.port().unwrap_or(0);
    let host = cfg.host();
    let probe = probe_host(&host);
    let answers = p.health(&probe, port).await;
    let addresses = if p.windows() {
        p.netstat()
            .await
            .ok()
            .map(|out| listening_addresses(&out, port))
    } else {
        None
    };
    if !answers {
        if addresses.as_ref().is_some_and(|a| !a.is_empty()) {
            return fail(
                t!("doctor.port.foreign", port = port),
                Some(t!("doctor.port.foreignHint")),
            );
        }
        return fail(
            t!("doctor.port.down", port = port),
            Some(t!("doctor.port.downHint")),
        );
    }
    let scope = t!(if is_loopback_host(&host) {
        "doctor.port.scopeLocal"
    } else {
        "doctor.port.scopeLan"
    });
    if let Some(a) = addresses.filter(|a| !a.is_empty()) {
        if !bind_matches(&a, &host) {
            return warn(
                t!("doctor.port.mismatch", actual = a.join(", "), host = host),
                Some(t!("doctor.port.mismatchHint")),
            );
        }
    }
    ok(t!(
        "doctor.port.ok",
        host = host,
        port = port,
        scope = scope
    ))
}

async fn check_tasks(p: &dyn Probes) -> Vec<Check> {
    if !p.windows() {
        return vec![warn(
            t!("doctor.windowsOnly", check = t!("doctor.task.check")),
            None,
        )];
    }
    let (current, legacy) = tokio::join!(p.task_exists(TASK_NAME), p.task_exists(LEGACY_TASK_NAME));
    vec![
        if current {
            ok(t!("doctor.task.ok", name = TASK_NAME))
        } else {
            warn(
                t!("doctor.task.missing", name = TASK_NAME),
                Some(t!("doctor.task.missingHint")),
            )
        },
        if legacy {
            warn(
                t!("doctor.task.legacyPresent", name = LEGACY_TASK_NAME),
                Some(t!("doctor.task.legacyHint", name = TASK_NAME)),
            )
        } else {
            ok(t!("doctor.task.legacyGone", name = LEGACY_TASK_NAME))
        },
    ]
}

async fn check_firewall(cfg: &Config, p: &dyn Probes) -> Check {
    let host = cfg.host();
    if is_loopback_host(&host) {
        return ok(t!("doctor.firewall.local", host = host));
    }
    if !p.windows() {
        return warn(
            t!("doctor.windowsOnly", check = t!("doctor.firewall.check")),
            None,
        );
    }
    let (current, legacy) = tokio::join!(
        p.firewall_rule(FIREWALL_RULE),
        p.firewall_rule(LEGACY_FIREWALL_RULE)
    );
    let (Some((count, enabled)), Some((legacy_count, _))) = (current, legacy) else {
        return warn(t!("doctor.firewall.unknown"), None);
    };
    let port = cfg.port().unwrap_or(0);
    let legacy_hint = Some(t!("doctor.firewall.legacyHint", name = FIREWALL_RULE));
    if enabled > 0 {
        return if legacy_count > 0 {
            warn(
                t!(
                    "doctor.firewall.legacyToo",
                    name = FIREWALL_RULE,
                    legacy = LEGACY_FIREWALL_RULE
                ),
                legacy_hint,
            )
        } else {
            ok(t!("doctor.firewall.ok", name = FIREWALL_RULE))
        };
    }
    if count > 0 {
        return warn(
            t!("doctor.firewall.disabled", name = FIREWALL_RULE),
            Some(t!("doctor.firewall.disabledHint")),
        );
    }
    if legacy_count > 0 {
        return warn(
            t!("doctor.firewall.legacy", legacy = LEGACY_FIREWALL_RULE),
            legacy_hint,
        );
    }
    warn(
        t!("doctor.firewall.missing", name = FIREWALL_RULE),
        Some(t!(
            "doctor.firewall.addHint",
            name = FIREWALL_RULE,
            port = port
        )),
    )
}

/// Automatic updates: off, never checked, up to date, an update waiting, a rolled back update, or the reason the
/// last check failed. Reads `update-state.json` only.
pub fn check_update(cfg: &Config, p: &dyn Probes) -> Check {
    if !p.windows() {
        return warn(
            t!("doctor.windowsOnly", check = t!("doctor.update.check")),
            None,
        );
    }
    let auto = cfg.auto_update();
    let st = p
        .update_state()
        .map(|t| crate::update::state::parse(&t))
        .unwrap_or_default();
    let current = p.version();
    let time = crate::util::local_time(st.last_check);
    if let Some(v) = st
        .rolled_back
        .as_deref()
        .filter(|v| codehop_core::update::is_newer(&current, v))
    {
        return warn(
            t!("doctor.update.rolledBack", version = v),
            Some(t!("doctor.update.failedHint")),
        );
    }
    if let Some(reason) = &st.error {
        return warn(
            t!("doctor.update.failed", time = time, reason = reason),
            Some(t!("doctor.update.failedHint")),
        );
    }
    if !auto {
        return ok(t!("doctor.update.off"));
    }
    if st.last_check <= 0 {
        return ok(t!("doctor.update.never"));
    }
    match st
        .latest
        .as_deref()
        .filter(|l| codehop_core::update::is_newer(&current, l))
    {
        Some(latest) => ok(t!("doctor.update.pending", version = latest, time = time)),
        None => ok(t!("doctor.update.current", version = current, time = time)),
    }
}

/// Runs every check. Checks that need the configuration are skipped when it is missing or broken.
pub async fn run_checks(p: &dyn Probes) -> Vec<Check> {
    let mut results = vec![check_version(&p.version())];
    let file = config::config_path().display().to_string();
    let (cfg, result) = match p.read_config() {
        Ok(raw) => check_config(raw.as_deref(), &file),
        // unreadable file (permissions, locked): same advice as for broken JSON
        Err(_) => (
            None,
            fail(
                t!("doctor.config.invalid", path = file),
                Some(t!("doctor.config.invalidHint")),
            ),
        ),
    };
    results.push(result);
    let Some(cfg) = cfg else {
        return results;
    };
    results.extend(check_tokens(&cfg));
    let (secrets, gmail, outlook, port, tasks, firewall) = tokio::join!(
        check_secrets(&cfg, p),
        check_gmail(&cfg, p),
        check_outlook(&cfg, p),
        check_port(&cfg, p),
        check_tasks(p),
        check_firewall(&cfg, p),
    );
    results.extend([secrets, gmail, outlook, port]);
    results.extend(tasks);
    results.push(firewall);
    results.push(check_update(&cfg, p));
    results
}

/// Prints the report; returns the exit code.
pub async fn main() -> i32 {
    let results = run_checks(&SystemProbes).await;
    println!("{}", format_report(&results));
    summarize(&results).exit_code
}

#[cfg(test)]
mod tests;
