//! The updater of the APK distributed on GitHub: looks up the latest published release, checks its signed
//! `update.json` with `codehop_core::update`, and downloads and verifies the APK into the app's cache, so one tap on
//! the notification can hand it to Android's package installer.
//!
//! Only the release-key build from GitHub calls this. The app decides that at run time (its signing certificate
//! must be the release certificate, it must not be a debug build, and the Gradle property `codehop.updater` must not
//! be `false`, which the F-Droid recipe sets); F-Droid builds and debug builds never create an [`Updater`].
//!
//! One check, [`Updater::check`]:
//!
//! 1. `GET {api}/repos/Henner4746/code-autofill/releases/latest` (the newest published release; drafts and
//!    pre-releases are not listed there).
//! 2. Download the release's assets `update.json` and `update.json.sig` through the asset API
//!    (`{api}/repos/.../releases/assets/{id}`), so every request starts at the API host;
//!    [`codehop_core::update::verify_manifest`] checks the signature (one of the keys built into the app) and the
//!    shape.
//! 3. [`codehop_core::update::is_newer`] against the installed version, and the manifest's Android `versionCode`
//!    must be above the installed one (Android refuses a lower or equal one anyway).
//! 4. Stream the APK named in the manifest into `{dir}/{name}.part` through a [`Sha256Check`], stop as soon as it
//!    grows past the announced size, check size and SHA-256 ([`Sha256Check::finish_entry`]) and rename it to
//!    `{dir}/{name}`. Anything that fails deletes the partial file. A file that is already there and matches is
//!    used again without a download; every other file in `dir` is deleted (stale downloads).
//!
//! Android then checks on installation that the APK carries the same signing certificate as the installed app, so
//! the update chain is: the release key signs the APK, the update signing key signs its hash, the app checks both.
//!
//! [`update_schedule`] and [`update_job_due`] decide when the app's background jobs look for an update.

use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use codehop_core::update::{
    self as core_update, CHECK_INTERVAL_MS, CHECK_JITTER_MS, FileEntry, MAX_MANIFEST_BYTES,
    Manifest, Sha256Check, UpdateError,
};
use serde_json::Value;

use crate::{lock, now_ms};

/// The GitHub API the release build talks to. Only a test build type of the app passes another base.
pub const GITHUB_API: &str = "https://api.github.com";

/// The repository whose releases carry the APK and `update.json`.
pub const REPO: &str = "Henner4746/code-autofill";

/// Name of the manifest asset.
pub const MANIFEST_ASSET: &str = "update.json";

/// Name of the signature asset.
pub const SIGNATURE_ASSET: &str = "update.json.sig";

/// Largest answer of `releases/latest` read (a release with a few assets is a few kilobytes).
const MAX_RELEASE_JSON: u64 = 1024 * 1024;

/// Largest signature file read (Base64 of 64 bytes plus a line break).
const MAX_SIGNATURE: u64 = 1024;

/// Connect timeout and the longest silence while reading.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const READ_TIMEOUT: Duration = Duration::from_secs(30);

/// One check at a time in the process: the background job and "Check for updates" share the download folder.
static RUNNING: Mutex<()> = Mutex::new(());

/// The APK of a newer release, downloaded and verified.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ReadyUpdate {
    /// The release version (`"2.0.1"`).
    pub version: String,
    /// The APK's `versionCode` as the signed manifest gives it.
    pub version_code: i64,
    /// Absolute path of the verified APK in the download folder.
    pub path: String,
    /// Size in bytes, as signed.
    pub size: i64,
    /// SHA-256 (lower-case hex), as signed; [`verify_update_file`] checks the file against it again before install.
    pub sha256: String,
    /// False when a verified file from an earlier check was used again.
    pub downloaded: bool,
}

/// The result of a check that worked.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum UpdateOutcome {
    /// The installed version is the latest release (or newer than it).
    UpToDate { latest: String },
    /// A newer release exists, but its manifest lists no APK (it is listed only when signed with the release key).
    NoApk { version: String },
    /// A newer APK is downloaded and verified.
    Ready { update: ReadyUpdate },
}

/// Why a check failed. Nothing is installed and no partial file is left behind.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Error)]
pub enum UpdateCheckError {
    /// GitHub's rate limit for requests without sign-in is used up (60 an hour per address). `reset_at` is when it
    /// resets (epoch milliseconds), when GitHub said so.
    RateLimited { reset_at: Option<i64> },
    /// The repository has no published release.
    NoRelease,
    /// The latest release carries no signed `update.json` (it was published without the update signing key).
    NoManifest { tag: String },
    /// GitHub answered with another status.
    Http { status: u16 },
    /// No answer (no network, DNS, TLS, timeout) or an answer that could not be read.
    Network { reason: String },
    /// `update.json` is not signed by a trusted key or is malformed.
    Untrusted { reason: String },
    /// The signed manifest offers a newer version whose `versionCode` is not above the installed one.
    VersionCode { offered: i64, installed: i64 },
    /// The APK is missing from the release or does not match the signed size and SHA-256.
    Download { reason: String },
    /// The download folder could not be written.
    Storage { reason: String },
    /// [`Updater::cancel`] was called.
    Cancelled,
}

impl std::fmt::Display for UpdateCheckError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RateLimited { reset_at: Some(t) } => {
                write!(f, "GitHub rate limit reached until {t}")
            }
            Self::RateLimited { reset_at: None } => f.write_str("GitHub rate limit reached"),
            Self::NoRelease => f.write_str("no published release"),
            Self::NoManifest { tag } => write!(f, "release {tag} has no signed update.json"),
            Self::Http { status } => write!(f, "GitHub answered HTTP {status}"),
            Self::Network { reason } => f.write_str(reason),
            Self::Untrusted { reason } => f.write_str(reason),
            Self::VersionCode { offered, installed } => write!(
                f,
                "release versionCode {offered} is not above the installed {installed}"
            ),
            Self::Download { reason } => f.write_str(reason),
            Self::Storage { reason } => write!(f, "cannot write the download: {reason}"),
            Self::Cancelled => f.write_str("cancelled"),
        }
    }
}

impl std::error::Error for UpdateCheckError {}

impl From<ureq::Error> for UpdateCheckError {
    fn from(e: ureq::Error) -> Self {
        UpdateCheckError::Network {
            reason: e.to_string(),
        }
    }
}

fn storage(e: std::io::Error) -> UpdateCheckError {
    UpdateCheckError::Storage {
        reason: e.to_string(),
    }
}

/// One asset of a GitHub release.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Asset {
    id: u64,
    name: String,
}

/// The parts of `releases/latest` the updater reads.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Release {
    tag: String,
    assets: Vec<Asset>,
}

impl Release {
    fn asset(&self, name: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name == name)
    }
}

fn parse_release(text: &str) -> Result<Release, UpdateCheckError> {
    let v: Value = serde_json::from_str(text).map_err(|e| UpdateCheckError::Network {
        reason: format!("invalid release JSON: {e}"),
    })?;
    let tag = v
        .get("tag_name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let assets = v
        .get("assets")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|a| {
                    Some(Asset {
                        id: a.get("id")?.as_u64()?,
                        name: a.get("name")?.as_str()?.to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Release { tag, assets })
}

/// Checks GitHub for a newer signed APK and downloads it. Created by the app only in the release-key build from
/// GitHub; one per check (the background job, or "Check for updates" on the main screen).
#[derive(uniffi::Object)]
pub struct Updater {
    agent: ureq::Agent,
    api: String,
    user_agent: String,
    version: String,
    version_code: i64,
    keys: Vec<[u8; 32]>,
    cancelled: AtomicBool,
}

#[uniffi::export]
impl Updater {
    /// An updater for the installed `version` (`BuildConfig.VERSION_NAME`) and `version_code`
    /// (`BuildConfig.VERSION_CODE`) that asks the API at `api` ([`GITHUB_API`] in the release build). Manifests must
    /// be signed by a key of `codehop_core::update::TRUSTED_KEYS`.
    #[uniffi::constructor]
    pub fn new(api: String, version: String, version_code: i64) -> Arc<Self> {
        Arc::new(Self::with_keys(
            &api,
            &version,
            version_code,
            core_update::TRUSTED_KEYS,
        ))
    }

    /// Looks for a newer release and, if there is one with an APK, downloads and verifies it into `dir` (created if
    /// missing; the app passes a folder in its cache). Blocking: call it on a background thread. Waits while another
    /// check of the process runs.
    pub fn check(&self, dir: String) -> Result<UpdateOutcome, UpdateCheckError> {
        let _one = lock(&RUNNING);
        self.check_in(Path::new(&dir))
    }

    /// Stops a running check at its next chunk (the job was stopped by the system). The check then fails with
    /// [`UpdateCheckError::Cancelled`] and deletes its partial download.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }
}

impl Updater {
    /// [`Updater::new`] with the trusted keys passed in: the tests sign their manifests with a test key.
    pub fn with_keys(api: &str, version: &str, version_code: i64, keys: &[[u8; 32]]) -> Self {
        let api = api.trim_end_matches('/').to_string();
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            // An https API never redirects to plain http (GitHub sends asset downloads to its https CDN)
            .https_only(api.starts_with("https://"))
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_per_read(Some(READ_TIMEOUT))
            .build()
            .into();
        Updater {
            agent,
            api,
            user_agent: format!("codehop-android/{version}"),
            version: version.to_string(),
            version_code,
            keys: keys.to_vec(),
            cancelled: AtomicBool::new(false),
        }
    }

    fn check_cancelled(&self) -> Result<(), UpdateCheckError> {
        if self.cancelled.load(Ordering::SeqCst) {
            Err(UpdateCheckError::Cancelled)
        } else {
            Ok(())
        }
    }

    fn check_in(&self, dir: &Path) -> Result<UpdateOutcome, UpdateCheckError> {
        self.check_cancelled()?;
        let release = self.latest_release()?;
        let (Some(manifest_asset), Some(sig_asset)) = (
            release.asset(MANIFEST_ASSET),
            release.asset(SIGNATURE_ASSET),
        ) else {
            return Err(UpdateCheckError::NoManifest { tag: release.tag });
        };
        let json = self.small_asset(manifest_asset.id, MAX_MANIFEST_BYTES as u64 + 1)?;
        let sig = self.small_asset(sig_asset.id, MAX_SIGNATURE)?;
        let sig = String::from_utf8_lossy(&sig);
        let manifest = core_update::verify_manifest_with(&json, &sig, &self.keys).map_err(|e| {
            UpdateCheckError::Untrusted {
                reason: e.to_string(),
            }
        })?;
        if !core_update::is_newer(&self.version, &manifest.version) {
            clear_dir(dir);
            return Ok(UpdateOutcome::UpToDate {
                latest: manifest.version,
            });
        }
        let Some(entry) = manifest.file(core_update::ANDROID) else {
            clear_dir(dir);
            return Ok(UpdateOutcome::NoApk {
                version: manifest.version,
            });
        };
        let offered = entry.version_code.unwrap_or(0) as i64;
        if offered <= self.version_code {
            clear_dir(dir);
            return Err(UpdateCheckError::VersionCode {
                offered,
                installed: self.version_code,
            });
        }
        let Some(apk) = release.asset(&entry.name) else {
            return Err(UpdateCheckError::Download {
                reason: format!("release {} has no asset {}", release.tag, entry.name),
            });
        };
        let (path, downloaded) = self.download(apk.id, entry, dir)?;
        Ok(UpdateOutcome::Ready {
            update: ready(&manifest, entry, &path, downloaded),
        })
    }

    fn get(
        &self,
        path: &str,
        accept: &str,
    ) -> Result<ureq::http::Response<ureq::Body>, UpdateCheckError> {
        let url = format!("{}{path}", self.api);
        let resp = self
            .agent
            .get(&url)
            .header("User-Agent", &self.user_agent)
            .header("Accept", accept)
            .header("X-GitHub-Api-Version", "2022-11-28")
            .call()?;
        let status = resp.status().as_u16();
        if (200..300).contains(&status) {
            return Ok(resp);
        }
        if let Some(reset_at) = rate_limit(status, resp.headers()) {
            return Err(UpdateCheckError::RateLimited { reset_at });
        }
        Err(UpdateCheckError::Http { status })
    }

    fn latest_release(&self) -> Result<Release, UpdateCheckError> {
        let resp = match self.get(
            &format!("/repos/{REPO}/releases/latest"),
            "application/vnd.github+json",
        ) {
            Err(UpdateCheckError::Http { status: 404 }) => return Err(UpdateCheckError::NoRelease),
            other => other?,
        };
        let text = resp
            .into_body()
            .into_with_config()
            .limit(MAX_RELEASE_JSON)
            .read_to_string()?;
        parse_release(&text)
    }

    fn asset_path(id: u64) -> String {
        format!("/repos/{REPO}/releases/assets/{id}")
    }

    /// A small asset (the manifest, the signature), read whole, at most `limit` bytes.
    fn small_asset(&self, id: u64, limit: u64) -> Result<Vec<u8>, UpdateCheckError> {
        self.check_cancelled()?;
        let resp = self.get(&Self::asset_path(id), "application/octet-stream")?;
        let mut body = Vec::new();
        resp.into_body()
            .into_reader()
            .take(limit)
            .read_to_end(&mut body)
            .map_err(|e| UpdateCheckError::Network {
                reason: e.to_string(),
            })?;
        Ok(body)
    }

    /// The verified APK at `dir/name`: an earlier download if it still matches, otherwise a new one. Every other
    /// file in `dir` is deleted.
    fn download(
        &self,
        id: u64,
        entry: &FileEntry,
        dir: &Path,
    ) -> Result<(PathBuf, bool), UpdateCheckError> {
        fs::create_dir_all(dir).map_err(storage)?;
        let dest = dir.join(&entry.name);
        clear_dir_except(dir, &entry.name);
        if file_matches(&dest, &entry.sha256, entry.size) {
            return Ok((dest, false));
        }
        let _ = fs::remove_file(&dest);
        let part = dir.join(format!("{}.part", entry.name));
        let result = self.stream(id, entry, &part);
        if let Err(e) = result {
            let _ = fs::remove_file(&part);
            return Err(e);
        }
        if let Err(e) = fs::rename(&part, &dest) {
            let _ = fs::remove_file(&part);
            return Err(storage(e));
        }
        Ok((dest, true))
    }

    fn stream(&self, id: u64, entry: &FileEntry, part: &Path) -> Result<(), UpdateCheckError> {
        self.check_cancelled()?;
        let resp = self.get(&Self::asset_path(id), "application/octet-stream")?;
        let mut reader = resp.into_body().into_reader();
        let mut file = File::create(part).map_err(storage)?;
        let mut check = Sha256Check::new();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            self.check_cancelled()?;
            let n = match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => {
                    return Err(UpdateCheckError::Network {
                        reason: e.to_string(),
                    });
                }
            };
            check.update(&buf[..n]);
            if check.len() > entry.size {
                return Err(download_error(UpdateError::SizeMismatch {
                    expected: entry.size,
                    actual: check.len(),
                }));
            }
            file.write_all(&buf[..n]).map_err(storage)?;
        }
        check.finish_entry(entry).map_err(download_error)?;
        file.sync_all().map_err(storage)?;
        Ok(())
    }
}

fn download_error(e: UpdateError) -> UpdateCheckError {
    UpdateCheckError::Download {
        reason: e.to_string(),
    }
}

fn ready(manifest: &Manifest, entry: &FileEntry, path: &Path, downloaded: bool) -> ReadyUpdate {
    ReadyUpdate {
        version: manifest.version.clone(),
        version_code: entry.version_code.unwrap_or(0) as i64,
        path: path.to_string_lossy().into_owned(),
        size: entry.size as i64,
        sha256: entry.sha256.clone(),
        downloaded,
    }
}

/// GitHub's answer when the rate limit is used up: 403 or 429 with `x-ratelimit-remaining: 0`, or 429 alone.
/// `Some(reset_at)` (epoch milliseconds from `x-ratelimit-reset` or `retry-after`, if given) when rate limited.
fn rate_limit(status: u16, headers: &ureq::http::HeaderMap) -> Option<Option<i64>> {
    let header = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .and_then(|v| v.parse::<i64>().ok())
    };
    let exhausted = header("x-ratelimit-remaining") == Some(0);
    if !(status == 429 || (status == 403 && exhausted)) {
        return None;
    }
    let reset = header("x-ratelimit-reset")
        .map(|s| s.saturating_mul(1000))
        .or_else(|| header("retry-after").map(|s| now_ms().saturating_add(s.saturating_mul(1000))));
    Some(reset)
}

/// Whether `path` is a file of exactly `size` bytes with the SHA-256 `sha256`.
fn file_matches(path: &Path, sha256: &str, size: u64) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    if file.metadata().map(|m| m.len()).ok() != Some(size) {
        return false;
    }
    let mut check = Sha256Check::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => check.update(&buf[..n]),
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return false,
        }
    }
    check.finish(sha256, size).is_ok()
}

fn clear_dir_except(dir: &Path, keep: &str) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        if e.file_name().to_str() == Some(keep) {
            continue;
        }
        let p = e.path();
        if p.is_dir() {
            let _ = fs::remove_dir_all(&p);
        } else {
            let _ = fs::remove_file(&p);
        }
    }
}

fn clear_dir(dir: &Path) {
    clear_dir_except(dir, "");
}

/// Checks the downloaded APK once more right before it is handed to the package installer: `path` must still have
/// the size and SHA-256 the signed manifest gave.
#[uniffi::export]
pub fn verify_update_file(path: String, sha256: String, size: i64) -> bool {
    size > 0 && file_matches(Path::new(&path), &sha256, size as u64)
}

/// Deletes every downloaded update in `dir` (after the app was updated, or when the download is no longer wanted).
#[uniffi::export]
pub fn clear_update_downloads(dir: String) {
    clear_dir(Path::new(&dir));
}

// ---------------------------------------------------------------------------------------------- When to check

/// Delay of the first check after the app was installed or updated: one hour ...
pub const FIRST_CHECK_DELAY_MS: i64 = 60 * 60 * 1000;
/// ... plus up to half an hour of jitter.
pub const FIRST_CHECK_JITTER_MS: i64 = 30 * 60 * 1000;
/// The fallback job's period: it checks over any network (also metered) when no check succeeded for this long.
pub const FALLBACK_PERIOD_MS: i64 = 3 * CHECK_INTERVAL_MS;

/// The app's three update jobs (Android JobScheduler).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum UpdateJob {
    /// One check about an hour after an install or update.
    First,
    /// The daily check, on an unmetered network.
    Daily,
    /// Every three days on any network, for phones that are rarely on Wi-Fi.
    Fallback,
}

/// The timing of the update jobs for one install.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct UpdateSchedule {
    /// Minimum latency of [`UpdateJob::First`]: [`FIRST_CHECK_DELAY_MS`] plus up to [`FIRST_CHECK_JITTER_MS`].
    pub first_delay_ms: i64,
    /// Period of [`UpdateJob::Daily`]: `codehop_core::update::CHECK_INTERVAL_MS` (one day).
    pub daily_period_ms: i64,
    /// Flex window of [`UpdateJob::Daily`] (Android runs a periodic job anywhere in the last `flex` of its period):
    /// `codehop_core::update::CHECK_JITTER_MS` (two hours).
    pub daily_flex_ms: i64,
    /// Period of [`UpdateJob::Fallback`]: [`FALLBACK_PERIOD_MS`].
    pub fallback_period_ms: i64,
    /// Flex window of [`UpdateJob::Fallback`].
    pub fallback_flex_ms: i64,
}

/// The timing of the update jobs. `seed` is a random number the app saves once per install, so installs spread
/// their first check (`codehop_core::update::jitter_ms`).
#[uniffi::export]
pub fn update_schedule(seed: i64) -> UpdateSchedule {
    UpdateSchedule {
        first_delay_ms: FIRST_CHECK_DELAY_MS
            + core_update::jitter_ms(seed as u64, FIRST_CHECK_JITTER_MS),
        daily_period_ms: CHECK_INTERVAL_MS,
        daily_flex_ms: CHECK_JITTER_MS,
        fallback_period_ms: FALLBACK_PERIOD_MS,
        fallback_flex_ms: CHECK_JITTER_MS,
    }
}

/// Whether a job that Android started should really ask GitHub, given the last check (successful or not) and the
/// last successful one (epoch milliseconds, 0 = never). A check through the button counts too, so the jobs never
/// add a request shortly after one:
///
/// - [`UpdateJob::First`]: unless a check ran in the last half hour.
/// - [`UpdateJob::Daily`]: unless a check ran in the last 22 hours (the period minus the flex window, so a run early
///   in its window still counts as due).
/// - [`UpdateJob::Fallback`]: only when no check succeeded in the last three days minus the flex window; otherwise
///   the daily job on Wi-Fi did the work.
///
/// A last check in the future (the clock was set back) makes every job due (`codehop_core::update::check_due`).
#[uniffi::export]
pub fn update_job_due(
    job: UpdateJob,
    now_ms: i64,
    last_check_ms: i64,
    last_success_ms: i64,
) -> bool {
    match job {
        UpdateJob::First => core_update::check_due(now_ms, last_check_ms, FIRST_CHECK_JITTER_MS),
        UpdateJob::Daily => {
            core_update::check_due(now_ms, last_check_ms, CHECK_INTERVAL_MS - CHECK_JITTER_MS)
        }
        UpdateJob::Fallback => core_update::check_due(
            now_ms,
            last_success_ms,
            FALLBACK_PERIOD_MS - CHECK_JITTER_MS,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: i64 = 60 * 60 * 1000;
    const NOW: i64 = 1_796_000_000_000;

    #[test]
    fn first_check_is_one_to_one_and_a_half_hours_after_install() {
        for seed in [0i64, 1, 42, -1, i64::MAX, i64::MIN, 0x5eed] {
            let s = update_schedule(seed);
            assert!(s.first_delay_ms >= HOUR, "{seed}");
            assert!(s.first_delay_ms < HOUR + HOUR / 2, "{seed}");
            assert_eq!(s.daily_period_ms, 24 * HOUR);
            assert_eq!(s.daily_flex_ms, 2 * HOUR);
            assert_eq!(s.fallback_period_ms, 72 * HOUR);
        }
        // The seed spreads installs
        let delays: std::collections::HashSet<i64> =
            (0..50).map(|s| update_schedule(s).first_delay_ms).collect();
        assert!(delays.len() > 40);
        // ... and is stable for one install
        assert_eq!(update_schedule(7), update_schedule(7));
    }

    #[test]
    fn first_job_skips_only_right_after_another_check() {
        assert!(update_job_due(UpdateJob::First, NOW, 0, 0));
        assert!(!update_job_due(UpdateJob::First, NOW, NOW - 10 * 60_000, 0));
        assert!(update_job_due(UpdateJob::First, NOW, NOW - HOUR, 0));
    }

    #[test]
    fn daily_job_runs_once_a_day() {
        assert!(update_job_due(UpdateJob::Daily, NOW, 0, 0));
        assert!(!update_job_due(
            UpdateJob::Daily,
            NOW,
            NOW - 5 * HOUR,
            NOW - 5 * HOUR
        ));
        assert!(!update_job_due(UpdateJob::Daily, NOW, NOW - 21 * HOUR, 0));
        assert!(update_job_due(UpdateJob::Daily, NOW, NOW - 22 * HOUR, 0));
        assert!(update_job_due(UpdateJob::Daily, NOW, NOW - 30 * HOUR, 0));
        // Clock set back
        assert!(update_job_due(
            UpdateJob::Daily,
            NOW,
            NOW + HOUR,
            NOW + HOUR
        ));
    }

    #[test]
    fn fallback_job_runs_only_without_a_recent_success() {
        assert!(update_job_due(UpdateJob::Fallback, NOW, NOW - HOUR, 0));
        assert!(!update_job_due(
            UpdateJob::Fallback,
            NOW,
            NOW - HOUR,
            NOW - 24 * HOUR
        ));
        assert!(!update_job_due(
            UpdateJob::Fallback,
            NOW,
            NOW - HOUR,
            NOW - 69 * HOUR
        ));
        assert!(update_job_due(
            UpdateJob::Fallback,
            NOW,
            NOW - HOUR,
            NOW - 70 * HOUR
        ));
        // Failing checks do not hold it back
        assert!(update_job_due(
            UpdateJob::Fallback,
            NOW,
            NOW - 60_000,
            NOW - 80 * HOUR
        ));
    }

    #[test]
    fn release_json_gives_tag_and_assets() {
        let r = parse_release(
            r#"{"tag_name":"v2.0.1","assets":[{"id":11,"name":"update.json","size":3},{"id":12,"name":"update.json.sig"},{"name":"no-id"},{"id":"x","name":"bad-id"}]}"#,
        )
        .unwrap();
        assert_eq!(r.tag, "v2.0.1");
        assert_eq!(
            r.assets,
            vec![
                Asset {
                    id: 11,
                    name: "update.json".into()
                },
                Asset {
                    id: 12,
                    name: "update.json.sig".into()
                }
            ]
        );
        assert!(parse_release("not json").is_err());
        assert_eq!(parse_release("{}").unwrap().assets, vec![]);
    }

    fn headers(list: &[(&'static str, &str)]) -> ureq::http::HeaderMap {
        let mut h = ureq::http::HeaderMap::new();
        for (k, v) in list {
            h.insert(*k, v.parse().unwrap());
        }
        h
    }

    #[test]
    fn rate_limit_answers() {
        let used_up = headers(&[
            ("x-ratelimit-remaining", "0"),
            ("x-ratelimit-reset", "1796003600"),
        ]);
        assert_eq!(rate_limit(403, &used_up), Some(Some(1_796_003_600_000)));
        assert_eq!(rate_limit(429, &used_up), Some(Some(1_796_003_600_000)));
        assert_eq!(rate_limit(429, &headers(&[])), Some(None));
        let retry = rate_limit(429, &headers(&[("retry-after", "60")]))
            .unwrap()
            .unwrap();
        assert!(retry > now_ms());
        // A 403 with requests left is something else (for example a blocked repository)
        assert_eq!(
            rate_limit(403, &headers(&[("x-ratelimit-remaining", "12")])),
            None
        );
        assert_eq!(rate_limit(403, &headers(&[])), None);
        assert_eq!(rate_limit(500, &used_up), None);
    }
}
