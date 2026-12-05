//! Silent self-update of the Windows companion from the GitHub releases of the repository.
//!
//! **What is trusted.** Only the latest *published* release (`/releases/latest`: never a draft or a pre-release) is
//! looked at. Its `update.json` must carry an Ed25519 signature (`update.json.sig`) by one of the keys built into
//! this program ([`codehop_core::update::TRUSTED_KEYS`]), checked by [`codehop_core::update::verify_manifest_with`]
//! before the manifest is read; its version must be newer than the running one
//! ([`codehop_core::update::is_newer`]: no downgrade, no pre-release for a stable install); and the program file is
//! streamed through a [`codehop_core::update::Sha256Check`] and kept only if size and SHA-256 match the signed entry.
//! A download that fails any check is deleted and never run. Requests carry no token; the User-Agent names the
//! version (`codehop-companion/<version>`). See [`github`].
//!
//! **When.** The first check runs 2 to 10 minutes after start (spread by a seed from the machine name and the start
//! time), then every [`codehop_core::update::CHECK_INTERVAL_MS`] plus up to
//! [`codehop_core::update::CHECK_JITTER_MS`] of jitter from the same seed. The time of the last check survives
//! restarts in `update-state.json` next to `config.json` ([`state`]). A failed check is retried after an hour,
//! doubling up to a day; a rate limit of the API (403/429) is waited out as the API asks. `"autoUpdate": false` in
//! `config.json` turns the automatic checks off; `codehop-companion update` still works. Debug builds check
//! automatically only when [`github::URL_ENV`] points them at a test server, so `cargo run` never replaces a
//! freshly built program with a release.
//!
//! **Never while a code is waiting.** The install waits in steps of [`POSTPONE_MS`] while the store holds an unused
//! code that has not expired, or while a code is expected (a nudge from the extension within the burst window: an
//! OTP field is open and a client is waiting for the code). The decision is the `busy` function the caller passes.
//!
//! **Install and restart** (Windows lets a running program's file be renamed, not replaced; see [`swap`]):
//!
//! 1. Download to `<exe>.new` and verify it; check it again right before the swap.
//! 2. Rename the running `<exe>` to `<exe>.old` and `<exe>.new` to `<exe>`.
//! 3. Hand a [`Handoff`] to the run loop (`app::run`), which stops the sources and closes the server, so the port is
//!    free.
//! 4. [`relaunch`]: start the new program with the same arguments, in the same working directory, detached and
//!    without a window, with [`swap::UPDATED_FROM_ENV`] set (it then retries binding the port for a few seconds).
//! 5. Wait up to [`READY_TIMEOUT`] until `GET /health` on the port reports the new version. Then this process exits
//!    with 0 and the new one deletes `<exe>.old` once this process is gone.
//! 6. If the new program exits early or does not answer in time, it is killed, the files are swapped back
//!    ([`swap::rollback`]) and this process starts its server and sources again on the old version. The version is
//!    remembered as rolled back and not installed automatically again (a later release is).
//!
//! A program in a folder without write access (for example under `C:\Program Files`) logs once that updates need
//! write access, and is not updated.
//!
//! The new process is not a child of the scheduled task's action any more, so until the next sign-in the task's
//! "restart after a crash" does not cover it; `autostart install` and `autostart remove` still find and stop it (same
//! program name and arguments).
pub mod cli;
pub mod github;
pub mod state;
pub mod swap;

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use codehop_core::update::{self as core, FileEntry, UpdateError};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

use self::github::{GitHub, Source};
use self::state::State;
use self::swap::{Paths, Relauncher};
use crate::config::Config;
use crate::log::Log;
use crate::store::Clock;
use crate::t;

/// The running version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The first check runs this long after start, plus up to [`FIRST_CHECK_SPAN_MS`].
pub const FIRST_CHECK_MIN_MS: i64 = 2 * 60 * 1000;
pub const FIRST_CHECK_SPAN_MS: i64 = 8 * 60 * 1000;
/// While a code is waiting, the install is tried again after this long.
pub const POSTPONE_MS: i64 = 10 * 60 * 1000;
/// A failed check is retried after this long, doubling with every further failure up to the check interval.
pub const RETRY_MS: i64 = 60 * 60 * 1000;
/// The new program must answer `/health` with its version within this time, or the update is rolled back.
pub const READY_TIMEOUT: Duration = Duration::from_secs(30);
/// The scheduler wakes up at least this often to look at the clock (sleep, hibernation, clock changes).
const MAX_SLEEP_MS: i64 = 60 * 60 * 1000;

/// The manifest's file key for this build, or `None` where no update is published (anything but Windows x64).
pub fn platform_key() -> Option<&'static str> {
    if cfg!(all(windows, target_arch = "x86_64")) {
        Some(core::COMPANION_WINDOWS_X64)
    } else {
        None
    }
}

/// Why a check or an install did not happen. The texts are English and carry no secrets (logs, `update-state.json`,
/// the `/api/update` answer).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The release API asked to wait this long (403/429).
    RateLimited { retry_after_ms: i64 },
    /// Any other non-success HTTP status.
    Status(u16),
    /// Connection, TLS, timeout or an unexpected answer.
    Network(String),
    /// The release is a draft or a pre-release.
    NotStable,
    /// The release lacks a file.
    MissingAsset(String),
    /// A small file (release JSON, manifest, signature) is larger than allowed.
    TooLarge(String),
    /// A URL outside the allowed hosts (or not https).
    Host(String),
    /// The manifest was refused (signature, shape).
    Manifest(UpdateError),
    /// The signed manifest has no file for this platform.
    NoFile,
    /// The downloaded program does not match the manifest (size, SHA-256).
    File(UpdateError),
    /// Reading or writing files.
    Io(String),
    /// The program's folder is not writable.
    NoWriteAccess(String),
    /// No updates for this build (platform, unknown program location).
    Unavailable(String),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::RateLimited { retry_after_ms } => write!(
                f,
                "rate limited by the release API for {} minutes",
                ((*retry_after_ms).max(0) + 59_999) / 60_000
            ),
            Failure::Status(s) => write!(f, "the release API answered HTTP {s}"),
            Failure::Network(e) => write!(f, "network error: {e}"),
            Failure::NotStable => {
                f.write_str("the latest release is not a published stable release")
            }
            Failure::MissingAsset(name) => write!(f, "the release has no {name}"),
            Failure::TooLarge(what) => write!(f, "{what} is larger than allowed"),
            Failure::Host(host) => write!(f, "refused to fetch from {host:?}"),
            Failure::Manifest(e) | Failure::File(e) => e.fmt(f),
            Failure::NoFile => f.write_str("the update manifest has no Windows x64 companion"),
            Failure::Io(e) => f.write_str(e),
            Failure::NoWriteAccess(dir) => write!(f, "no write access to {dir}"),
            Failure::Unavailable(why) => f.write_str(why),
        }
    }
}

/// How the updater is set up.
#[derive(Clone, Debug)]
pub struct Settings {
    /// The running version.
    pub current: String,
    /// The manifest's file key for this build ([`platform_key`]).
    pub platform: Option<&'static str>,
    pub source: Source,
    /// The Ed25519 keys whose signatures are accepted: [`core::TRUSTED_KEYS`] (tests pass their own).
    pub keys: Vec<[u8; 32]>,
    /// `update-state.json`.
    pub state_path: PathBuf,
    /// The running program; `None` if unknown.
    pub paths: Option<Paths>,
    /// Automatic checks on.
    pub auto: bool,
    /// Spreads the checks of different installs ([`seed`]).
    pub seed: u64,
}

impl Settings {
    /// The settings of this program: GitHub (or the override of a test build), the built-in keys, the data
    /// directory, the running executable and `autoUpdate` from the configuration.
    pub fn for_this_install(cfg: &Config, start_ms: i64) -> Settings {
        let machine = std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .unwrap_or_default();
        Settings {
            current: VERSION.to_string(),
            platform: platform_key(),
            source: Source::from_env(),
            keys: core::TRUSTED_KEYS.to_vec(),
            state_path: state::path(),
            paths: Paths::current(),
            auto: auto_enabled(cfg.auto_update()),
            seed: seed(&machine, start_ms),
        }
    }
}

/// Whether automatic checks run: the configuration allows them, and this is a release build or a test build pointed
/// at a test server.
pub fn auto_enabled(configured: bool) -> bool {
    configured && (cfg!(not(debug_assertions)) || github::override_url().is_some())
}

/// The jitter seed: FNV-1a of the machine name, mixed with the start time.
pub fn seed(machine: &str, start_ms: i64) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in machine.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h ^ (start_ms as u64)
}

/// Delay of the first check after start: 2 to 10 minutes.
pub fn first_check_delay_ms(seed: u64) -> i64 {
    FIRST_CHECK_MIN_MS + core::jitter_ms(seed, FIRST_CHECK_SPAN_MS)
}

/// The interval after the last check: a day plus jitter, or after failures an hour doubling up to a day.
pub fn interval_ms(state: &State, seed: u64) -> i64 {
    if state.failures > 0 {
        let shift = (state.failures - 1).min(5);
        (RETRY_MS << shift).min(core::CHECK_INTERVAL_MS)
    } else {
        core::CHECK_INTERVAL_MS + core::jitter_ms(seed, core::CHECK_JITTER_MS)
    }
}

/// The end of a rate limit, unless it lies implausibly far ahead (the clock was set back).
fn rate_limit_end(now: i64, state: &State) -> Option<i64> {
    (state.not_before > 0 && state.not_before - now <= core::CHECK_INTERVAL_MS)
        .then_some(state.not_before)
}

/// Whether an automatic check is due at `now`: at the end of a rate limit, else after [`interval_ms`].
pub fn due(now: i64, state: &State, seed: u64) -> bool {
    match rate_limit_end(now, state) {
        Some(end) => now >= end,
        None => core::check_due(now, state.last_check, interval_ms(state, seed)),
    }
}

/// When the next automatic check is due (epoch ms); `now` if it is due already.
pub fn next_check_at(now: i64, state: &State, seed: u64) -> i64 {
    if due(now, state, seed) {
        return now;
    }
    rate_limit_end(now, state)
        .unwrap_or_else(|| state.last_check.saturating_add(interval_ms(state, seed)))
        .max(now)
}

/// What a check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Checked {
    /// The release is not newer than the running version.
    UpToDate { latest: String },
    /// A newer release, verified manifest, with the file to download.
    Available(Available),
}

/// A newer release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Available {
    pub version: String,
    pub entry: FileEntry,
    pub url: String,
}

/// The result of an update request (`codehop-companion update`, `POST /api/update`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Already the newest version.
    Current,
    /// Downloaded and verified; the companion restarts with it now.
    Installing,
    /// Downloaded and verified; waits until no code is waiting.
    Postponed,
    /// The check or the download failed.
    Failed,
    /// No updates for this build or install.
    Unavailable,
}

impl Outcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Outcome::Current => "current",
            Outcome::Installing => "installing",
            Outcome::Postponed => "postponed",
            Outcome::Failed => "failed",
            Outcome::Unavailable => "unavailable",
        }
    }
}

/// The answer to an update request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub result: Outcome,
    pub latest: Option<String>,
    pub reason: Option<String>,
}

impl Reply {
    fn new(result: Outcome, latest: Option<&str>, reason: Option<String>) -> Reply {
        Reply {
            result,
            latest: latest.map(str::to_string),
            reason,
        }
    }

    /// The body of `POST /api/update` (docs/api.md).
    pub fn json(&self) -> Value {
        json!({
            "ok": true,
            "current": VERSION,
            "result": self.result.as_str(),
            "latest": self.latest,
            "reason": self.reason,
        })
    }
}

/// An update request to the running updater.
pub struct Request {
    pub reply: oneshot::Sender<Reply>,
}

/// The files are swapped; the run loop stops the server and calls [`relaunch`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handoff {
    pub paths: Paths,
    /// The installed version.
    pub version: String,
    /// The version that was running.
    pub from: String,
}

/// Whether the companion must not restart now (a code is waiting).
pub type BusyFn = Arc<dyn Fn() -> bool + Send + Sync>;

/// The update checker and installer of one running companion.
pub struct Updater {
    settings: Settings,
    github: GitHub,
    clock: Clock,
    busy: BusyFn,
    log: Log,
    postpone: Duration,
    no_write_logged: bool,
}

impl Updater {
    pub fn new(settings: Settings, clock: Clock, busy: BusyFn, log: Log) -> Updater {
        let github = GitHub::new(settings.source.clone(), &settings.current);
        Updater {
            settings,
            github,
            clock,
            busy,
            log,
            postpone: Duration::from_millis(POSTPONE_MS as u64),
            no_write_logged: false,
        }
    }

    /// Shortens the wait while a code is waiting (tests).
    pub fn with_postpone(mut self, postpone: Duration) -> Updater {
        self.postpone = postpone;
        self
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    fn now(&self) -> i64 {
        (self.clock)()
    }

    fn load(&self) -> State {
        state::load(&self.settings.state_path)
    }

    fn save(&self, s: &State) {
        if let Err(e) = state::save(&self.settings.state_path, s) {
            self.log.warn(t!(
                "update.stateFailed",
                path = self.settings.state_path.display(),
                message = e
            ));
        }
    }

    /// Asks the release API, checks the signed manifest and compares the versions. Writes nothing.
    pub async fn check(&self) -> Result<Checked, Failure> {
        let platform = self
            .settings
            .platform
            .ok_or_else(|| Failure::Unavailable(unavailable_reason()))?;
        let release = self.github.latest_release().await?;
        let (json, sig) = self.github.manifest(&release).await?;
        let manifest = core::verify_manifest_with(&json, &sig, &self.settings.keys)
            .map_err(Failure::Manifest)?;
        if !core::is_newer(&self.settings.current, &manifest.version) {
            return Ok(Checked::UpToDate {
                latest: manifest.version,
            });
        }
        let entry = manifest.file(platform).ok_or(Failure::NoFile)?.clone();
        let asset = release
            .asset(&entry.name)
            .ok_or_else(|| Failure::MissingAsset(entry.name.clone()))?;
        Ok(Checked::Available(Available {
            version: manifest.version.clone(),
            url: asset.browser_download_url.clone(),
            entry,
        }))
    }

    fn paths(&self) -> Result<&Paths, Failure> {
        self.settings
            .paths
            .as_ref()
            .ok_or_else(|| Failure::Unavailable("the program's location is unknown".into()))
    }

    /// Whether the program's folder can be written; logs it once per process when it cannot.
    fn writable(&mut self) -> Result<(), Failure> {
        let dir = self.paths()?.dir().to_path_buf();
        if swap::dir_writable(&dir) {
            return Ok(());
        }
        if !self.no_write_logged {
            self.no_write_logged = true;
            self.log
                .warn(t!("update.noWriteAccess", dir = dir.display()));
        }
        Err(Failure::NoWriteAccess(dir.display().to_string()))
    }

    /// Downloads the program to `<exe>.new`, verified against the manifest entry (deleted if it does not match).
    pub async fn download(&self, a: &Available) -> Result<(), Failure> {
        let paths = self.paths()?;
        self.github.download(&a.url, &a.entry, &paths.new).await
    }

    /// Checks `<exe>.new` once more and swaps it in ([`swap::swap`]). On failure `.new` is deleted.
    pub fn install_files(&self, entry: &FileEntry) -> Result<(), Failure> {
        let paths = self.paths()?;
        let r = swap::verify_file(&paths.new, entry)
            .map_err(|e| match e {
                swap::VerifyError::Check(e) => Failure::File(e),
                swap::VerifyError::Io(e) => Failure::Io(e.to_string()),
            })
            .and_then(|()| swap::swap(paths).map_err(|e| Failure::Io(e.to_string())));
        if r.is_err() {
            let _ = std::fs::remove_file(&paths.new);
        }
        r
    }

    /// One check, and the install if there is something newer. `manual` (a request) also installs a version that
    /// was rolled back before. Returns the [`Handoff`] once the files are swapped.
    pub async fn cycle(
        &mut self,
        manual: bool,
        mut reply: Option<oneshot::Sender<Reply>>,
        requests: &mut mpsc::Receiver<Request>,
    ) -> Option<Handoff> {
        let mut answer = |r: Reply| {
            if let Some(tx) = reply.take() {
                let _ = tx.send(r);
            }
        };
        if self.settings.platform.is_none() {
            answer(Reply::new(
                Outcome::Unavailable,
                None,
                Some(unavailable_reason()),
            ));
            return None;
        }
        let now = self.now();
        let mut st = self.load();
        if let Err(e) = self.writable() {
            let unavailable = matches!(e, Failure::Unavailable(_));
            st.last_check = now;
            st.error = Some(e.to_string());
            self.save(&st);
            let result = if unavailable {
                Outcome::Unavailable
            } else {
                Outcome::Failed
            };
            answer(Reply::new(result, None, Some(e.to_string())));
            return None;
        }
        let available = match self.check().await {
            Err(e) => {
                st.last_check = now;
                st.error = Some(e.to_string());
                match e {
                    Failure::RateLimited { retry_after_ms } => {
                        st.not_before = now + retry_after_ms;
                        self.log.warn(t!(
                            "update.rateLimited",
                            time = crate::util::local_time(st.not_before)
                        ));
                    }
                    _ => {
                        st.failures = st.failures.saturating_add(1);
                        self.log.warn(t!("update.failed", reason = e));
                    }
                }
                self.save(&st);
                answer(Reply::new(Outcome::Failed, None, Some(e.to_string())));
                return None;
            }
            Ok(Checked::UpToDate { latest }) => {
                st.last_check = now;
                st.latest = Some(latest.clone());
                st.error = None;
                st.failures = 0;
                st.not_before = 0;
                st.pending = None;
                self.save(&st);
                self.log
                    .info(t!("update.current", version = self.settings.current));
                answer(Reply::new(Outcome::Current, Some(&latest), None));
                return None;
            }
            Ok(Checked::Available(a)) => a,
        };
        st.last_check = now;
        st.latest = Some(available.version.clone());
        st.error = None;
        st.failures = 0;
        st.not_before = 0;
        if !manual && st.rolled_back.as_deref() == Some(available.version.as_str()) {
            self.save(&st);
            self.log
                .warn(t!("update.skipRolledBack", version = available.version));
            return None;
        }
        self.save(&st);
        self.log
            .info(t!("update.available", version = available.version));
        if let Err(e) = self.download(&available).await {
            st.error = Some(e.to_string());
            self.save(&st);
            self.log.warn(t!("update.failed", reason = e));
            answer(Reply::new(
                Outcome::Failed,
                Some(&available.version),
                Some(e.to_string()),
            ));
            return None;
        }
        self.log
            .info(t!("update.verified", version = available.version));
        st.pending = Some(available.version.clone());
        self.save(&st);

        let busy = (self.busy)();
        answer(Reply::new(
            if busy {
                Outcome::Postponed
            } else {
                Outcome::Installing
            },
            Some(&available.version),
            None,
        ));
        if busy {
            self.log.info(t!(
                "update.postponed",
                version = available.version,
                minutes = self.postpone.as_secs().div_ceil(60)
            ));
        }
        while (self.busy)() {
            tokio::select! {
                _ = tokio::time::sleep(self.postpone) => {}
                Some(req) = requests.recv() => {
                    let _ = req.reply.send(Reply::new(Outcome::Postponed, Some(&available.version), None));
                }
            }
        }
        if let Err(e) = self.install_files(&available.entry) {
            st.pending = None;
            st.error = Some(e.to_string());
            self.save(&st);
            self.log.warn(t!("update.failed", reason = e));
            return None;
        }
        self.log
            .info(t!("update.installing", version = available.version));
        if manual {
            // Gives the answer to `codehop-companion update` time to leave before the server closes
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        Some(Handoff {
            paths: self.paths().ok()?.clone(),
            version: available.version,
            from: self.settings.current.clone(),
        })
    }

    /// The scheduler: cleans up after the previous update, then checks when due and answers requests, until the
    /// files of an update are swapped; the [`Handoff`] then goes to `handoff` and the task ends.
    pub async fn run(
        mut self,
        mut requests: mpsc::Receiver<Request>,
        handoff: oneshot::Sender<Handoff>,
    ) {
        if let Some(paths) = self.settings.paths.clone() {
            tokio::spawn(cleanup_until_done(paths));
        }
        let seed = self.settings.seed;
        let mut wake = self.now() + first_check_delay_ms(seed);
        let mut open = true;
        loop {
            let now = self.now();
            if now >= wake {
                if self.settings.auto && due(now, &self.load(), seed) {
                    if let Some(h) = self.cycle(false, None, &mut requests).await {
                        let _ = handoff.send(h);
                        return;
                    }
                }
                let now = self.now();
                wake = next_check_at(now, &self.load(), seed).max(now + 60_000);
            }
            let sleep_ms = (wake - self.now()).clamp(1_000, MAX_SLEEP_MS) as u64;
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(sleep_ms)) => {}
                req = requests.recv(), if open => match req {
                    Some(req) => {
                        if let Some(h) = self.cycle(true, Some(req.reply), &mut requests).await {
                            let _ = handoff.send(h);
                            return;
                        }
                    }
                    None => open = false,
                },
            }
        }
    }
}

fn unavailable_reason() -> String {
    "updates are published for the Windows x64 companion only".to_string()
}

/// Deletes `.old` and `.new` left by an update, retrying every 15 seconds for 10 minutes while the previous process
/// still holds `.old`.
pub async fn cleanup_until_done(paths: Paths) {
    for _ in 0..40 {
        if swap::cleanup(&paths) {
            return;
        }
        tokio::time::sleep(Duration::from_secs(15)).await;
    }
}

/// Starts the installed version and waits until it answers; rolls back if it does not (see the module
/// documentation, steps 4 to 6). Returns `true` when the new version runs and this process should exit.
#[allow(clippy::too_many_arguments)]
pub async fn relaunch(
    h: &Handoff,
    r: &dyn Relauncher,
    args: &[OsString],
    cwd: &Path,
    state_path: &Path,
    clock: &Clock,
    log: &Log,
    timeout: Duration,
) -> bool {
    let reason = match r.spawn(&h.paths.exe, args, cwd, &h.from) {
        Err(e) => format!("cannot start the new version: {e}"),
        Ok(mut child) => {
            let deadline = tokio::time::Instant::now() + timeout;
            let reason = loop {
                if r.ready(&h.version).await {
                    let mut st = state::load(state_path);
                    st.installed = Some(h.version.clone());
                    st.installed_at = clock();
                    st.pending = None;
                    st.error = None;
                    st.rolled_back = None;
                    let _ = state::save(state_path, &st);
                    log.info(t!("update.restarted", version = h.version, from = h.from));
                    return true;
                }
                if child.exited() {
                    break "the new version exited right after it started".to_string();
                }
                if tokio::time::Instant::now() >= deadline {
                    break format!(
                        "the new version did not answer within {} seconds",
                        timeout.as_secs()
                    );
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            };
            child.kill();
            reason
        }
    };
    // The killed process may hold its file for a moment; renaming works anyway, but retry a few times
    let mut rolled = swap::rollback(&h.paths);
    for _ in 0..20 {
        if rolled.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
        rolled = swap::rollback(&h.paths);
    }
    let mut st = state::load(state_path);
    st.pending = None;
    st.rolled_back = Some(h.version.clone());
    st.error = Some(match &rolled {
        Ok(()) => format!("{reason}; rolled back to {}", h.from),
        Err(e) => format!("{reason}; rollback failed: {e}"),
    });
    let _ = state::save(state_path, &st);
    log.error(t!(
        "update.rolledBack",
        version = h.version,
        from = h.from,
        reason = st.error.as_deref().unwrap_or("")
    ));
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_check_two_to_ten_minutes_after_start() {
        for s in 0..500u64 {
            let d = first_check_delay_ms(seed("PC", s as i64 * 7919));
            assert!((2 * 60_000..10 * 60_000).contains(&d), "{d}");
        }
        assert_ne!(seed("PC-A", 1), seed("PC-B", 1));
        assert_ne!(seed("PC-A", 1), seed("PC-A", 2));
    }

    #[test]
    fn schedule() {
        let now = 1_800_000_000_000;
        let fresh = State::default();
        assert!(due(now, &fresh, 1), "never checked");
        assert_eq!(next_check_at(now, &fresh, 1), now);

        let checked = State {
            last_check: now,
            ..State::default()
        };
        let interval = interval_ms(&checked, 1);
        assert!(
            (core::CHECK_INTERVAL_MS..core::CHECK_INTERVAL_MS + core::CHECK_JITTER_MS)
                .contains(&interval)
        );
        assert!(!due(now + 1, &checked, 1));
        assert!(!due(now + interval - 1, &checked, 1));
        assert!(due(now + interval, &checked, 1));
        assert_eq!(next_check_at(now + 5, &checked, 1), now + interval);
        assert!(due(now - 1, &checked, 1), "clock set back");

        let failing = |failures| State {
            last_check: now,
            failures,
            ..State::default()
        };
        assert_eq!(interval_ms(&failing(1), 1), RETRY_MS);
        assert_eq!(interval_ms(&failing(2), 1), 2 * RETRY_MS);
        assert_eq!(interval_ms(&failing(4), 1), 8 * RETRY_MS);
        assert_eq!(interval_ms(&failing(9), 1), core::CHECK_INTERVAL_MS);
        assert!(due(now + RETRY_MS, &failing(1), 1));

        // A rate limit holds the next check back; one implausibly far ahead does not
        let limited = State {
            last_check: now - 2 * core::CHECK_INTERVAL_MS,
            not_before: now + 60_000,
            ..State::default()
        };
        assert!(!due(now, &limited, 1));
        assert!(due(now + 60_000, &limited, 1));
        assert_eq!(next_check_at(now, &limited, 1), now + 60_000);
        let far = State {
            not_before: now + 10 * core::CHECK_INTERVAL_MS,
            ..limited
        };
        assert!(due(now, &far, 1));
    }

    #[test]
    fn failures_read_well() {
        assert_eq!(
            Failure::RateLimited {
                retry_after_ms: 61_000
            }
            .to_string(),
            "rate limited by the release API for 2 minutes"
        );
        assert_eq!(
            Failure::Manifest(UpdateError::BadSignature).to_string(),
            "update manifest is not signed by a trusted key"
        );
        assert_eq!(
            Failure::NoWriteAccess(r"C:\Program Files\Codehop".into()).to_string(),
            r"no write access to C:\Program Files\Codehop"
        );
    }

    #[test]
    fn auto_needs_config_and_a_release_build_or_a_test_server() {
        assert!(!auto_enabled(false));
        assert_eq!(
            auto_enabled(true),
            cfg!(not(debug_assertions)) || github::override_url().is_some()
        );
    }
}
