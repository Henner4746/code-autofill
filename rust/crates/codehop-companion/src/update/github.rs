//! The release API and the downloads, over the crate's HTTP stack (reqwest with rustls and the Mozilla roots).
//!
//! Requests carry no token and no cookie; the only thing they tell about the install is the version in the
//! User-Agent (`codehop-companion/<version>`). In release builds only `https` URLs on `api.github.com`,
//! `github.com` and `*.githubusercontent.com` (where GitHub serves release files) are fetched, redirects included.

use std::path::Path;
use std::time::Duration;

use codehop_core::update::{FileEntry, Sha256Check};
use serde::Deserialize;
use tokio::io::AsyncWriteExt;

use super::Failure;

/// The latest published release of the repository (GitHub never returns drafts or pre-releases here).
pub const RELEASES_LATEST: &str =
    "https://api.github.com/repos/Henner4746/code-autofill/releases/latest";

/// Environment variable that points the updater at another release API: honoured in debug builds and in builds
/// with the cargo feature `update-url-override` only (see Cargo.toml).
pub const URL_ENV: &str = "CODEHOP_UPDATE_URL";

/// Time for one API or manifest request.
const API_TIMEOUT: Duration = Duration::from_secs(30);
/// Time for the whole program download (a few megabytes).
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// `update.json.sig` is 88 characters of Base64.
const SIG_MAX_BYTES: usize = 1024;
/// The release API's JSON for one release with a handful of files and generated notes.
const RELEASE_MAX_BYTES: usize = 1024 * 1024;
/// Wait after a rate limit without a usable header, and the bounds of any wait it asks for.
const RATE_LIMIT_DEFAULT_MS: i64 = 60 * 60 * 1000;
const RATE_LIMIT_MIN_MS: i64 = 60 * 1000;
const RATE_LIMIT_MAX_MS: i64 = 24 * 60 * 60 * 1000;

/// Where releases are looked up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// URL of the "latest release" API call.
    pub api_url: String,
    /// `true`: only `https` and GitHub's hosts (every release build). `false`: any URL (tests, the override).
    pub strict: bool,
}

impl Source {
    /// GitHub, strict.
    pub fn github() -> Source {
        Source {
            api_url: RELEASES_LATEST.to_string(),
            strict: true,
        }
    }

    /// A test server: any host, plain HTTP allowed.
    pub fn local(api_url: &str) -> Source {
        Source {
            api_url: api_url.to_string(),
            strict: false,
        }
    }

    /// GitHub, or [`URL_ENV`] where this build honours it.
    pub fn from_env() -> Source {
        match override_url() {
            Some(url) => Source::local(&url),
            None => Source::github(),
        }
    }
}

/// The value of [`URL_ENV`] if this build honours it and it is set.
pub fn override_url() -> Option<String> {
    #[cfg(any(debug_assertions, feature = "update-url-override"))]
    {
        std::env::var(URL_ENV).ok().filter(|v| !v.trim().is_empty())
    }
    #[cfg(not(any(debug_assertions, feature = "update-url-override")))]
    {
        None
    }
}

/// Whether a URL may be fetched from a strict source.
pub fn host_allowed(url: &url::Url) -> bool {
    if url.scheme() != "https" {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    host == "api.github.com" || host == "github.com" || host.ends_with(".githubusercontent.com")
}

/// One file of a release, as the API lists it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Asset {
    pub name: String,
    pub size: u64,
    pub browser_download_url: String,
}

/// The part of the API's release object the updater reads.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Release {
    pub tag_name: String,
    pub draft: bool,
    pub prerelease: bool,
    pub assets: Vec<Asset>,
}

impl Release {
    /// The asset with this exact name.
    pub fn asset(&self, name: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name == name)
    }
}

/// The HTTP client of the updater.
pub struct GitHub {
    http: reqwest::Client,
    source: Source,
    user_agent: String,
}

impl GitHub {
    pub fn new(source: Source, version: &str) -> GitHub {
        let strict = source.strict;
        let redirects = reqwest::redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() >= 5 {
                attempt.error("too many redirects")
            } else if strict && !host_allowed(attempt.url()) {
                let host = attempt.url().host_str().unwrap_or("").to_string();
                attempt.error(format!("redirect to {host} refused"))
            } else {
                attempt.follow()
            }
        });
        let http = reqwest::Client::builder()
            .use_preconfigured_tls((*crate::sources::net::tls_config()).clone())
            .connect_timeout(Duration::from_secs(20))
            .read_timeout(Duration::from_secs(60))
            .redirect(redirects)
            .build()
            .expect("HTTP client");
        GitHub {
            http,
            source,
            user_agent: format!("codehop-companion/{version}"),
        }
    }

    fn check_url(&self, url: &str) -> Result<(), Failure> {
        let parsed = url::Url::parse(url).map_err(|_| Failure::Host(url.to_string()))?;
        if self.source.strict && !host_allowed(&parsed) {
            return Err(Failure::Host(parsed.host_str().unwrap_or("").to_string()));
        }
        Ok(())
    }

    async fn get(
        &self,
        url: &str,
        accept: &str,
        timeout: Duration,
    ) -> Result<reqwest::Response, Failure> {
        self.check_url(url)?;
        let res = self
            .http
            .get(url)
            .header("user-agent", &self.user_agent)
            .header("accept", accept)
            .timeout(timeout)
            .send()
            .await
            .map_err(|e| Failure::Network(e.without_url().to_string()))?;
        if let Some(retry_after_ms) = rate_limit(&res, crate::util::now_ms()) {
            return Err(Failure::RateLimited { retry_after_ms });
        }
        if !res.status().is_success() {
            return Err(Failure::Status(res.status().as_u16()));
        }
        Ok(res)
    }

    /// Reads a whole small response, refusing more than `cap` bytes.
    async fn read_small(
        &self,
        url: &str,
        accept: &str,
        cap: usize,
        what: &str,
    ) -> Result<Vec<u8>, Failure> {
        let mut res = self.get(url, accept, API_TIMEOUT).await?;
        if res.content_length().is_some_and(|n| n > cap as u64) {
            return Err(Failure::TooLarge(what.to_string()));
        }
        let mut out = Vec::new();
        while let Some(chunk) = res
            .chunk()
            .await
            .map_err(|e| Failure::Network(e.without_url().to_string()))?
        {
            if out.len() + chunk.len() > cap {
                return Err(Failure::TooLarge(what.to_string()));
            }
            out.extend_from_slice(&chunk);
        }
        Ok(out)
    }

    /// The latest published release. Drafts and pre-releases are refused ([`Failure::NotStable`]).
    pub async fn latest_release(&self) -> Result<Release, Failure> {
        let url = self.source.api_url.clone();
        let body = self
            .read_small(
                &url,
                "application/vnd.github+json",
                RELEASE_MAX_BYTES,
                "release",
            )
            .await?;
        let release: Release = serde_json::from_slice(&body)
            .map_err(|e| Failure::Network(format!("unexpected release answer: {e}")))?;
        if release.draft || release.prerelease {
            return Err(Failure::NotStable);
        }
        Ok(release)
    }

    /// `update.json` and `update.json.sig` of a release, size-capped before any check.
    pub async fn manifest(&self, release: &Release) -> Result<(Vec<u8>, String), Failure> {
        let json_asset = release
            .asset("update.json")
            .ok_or_else(|| Failure::MissingAsset("update.json".into()))?;
        let sig_asset = release
            .asset("update.json.sig")
            .ok_or_else(|| Failure::MissingAsset("update.json.sig".into()))?;
        let json = self
            .read_small(
                &json_asset.browser_download_url,
                "application/octet-stream",
                codehop_core::update::MAX_MANIFEST_BYTES,
                "update.json",
            )
            .await?;
        let sig = self
            .read_small(
                &sig_asset.browser_download_url,
                "application/octet-stream",
                SIG_MAX_BYTES,
                "update.json.sig",
            )
            .await?;
        let sig = String::from_utf8(sig)
            .map_err(|_| Failure::Manifest(codehop_core::update::UpdateError::SignatureFormat))?;
        Ok((json, sig))
    }

    /// Streams `url` into `dest`, feeding every chunk to a [`Sha256Check`]; stops as soon as more bytes arrive than
    /// the manifest announces. The file is kept only if size and SHA-256 match `entry`; otherwise it is deleted.
    pub async fn download(&self, url: &str, entry: &FileEntry, dest: &Path) -> Result<(), Failure> {
        let r = self.download_inner(url, entry, dest).await;
        if r.is_err() {
            let _ = tokio::fs::remove_file(dest).await;
        }
        r
    }

    async fn download_inner(
        &self,
        url: &str,
        entry: &FileEntry,
        dest: &Path,
    ) -> Result<(), Failure> {
        let mut res = self
            .get(url, "application/octet-stream", DOWNLOAD_TIMEOUT)
            .await?;
        if let Some(n) = res.content_length().filter(|n| *n > entry.size) {
            return Err(Failure::File(
                codehop_core::update::UpdateError::SizeMismatch {
                    expected: entry.size,
                    actual: n,
                },
            ));
        }
        let mut file = tokio::fs::File::create(dest)
            .await
            .map_err(|e| Failure::Io(format!("{}: {e}", dest.display())))?;
        let mut check = Sha256Check::new();
        while let Some(chunk) = res
            .chunk()
            .await
            .map_err(|e| Failure::Network(e.without_url().to_string()))?
        {
            let total = check.len() + chunk.len() as u64;
            if total > entry.size {
                return Err(Failure::File(
                    codehop_core::update::UpdateError::SizeMismatch {
                        expected: entry.size,
                        actual: total,
                    },
                ));
            }
            check.update(&chunk);
            file.write_all(&chunk)
                .await
                .map_err(|e| Failure::Io(format!("{}: {e}", dest.display())))?;
        }
        file.flush()
            .await
            .and(file.sync_all().await)
            .map_err(|e| Failure::Io(format!("{}: {e}", dest.display())))?;
        drop(file);
        check.finish_entry(entry).map_err(Failure::File)
    }
}

/// If the answer is a rate limit (429, or 403 with `x-ratelimit-remaining: 0` or `retry-after`), how long to wait in
/// milliseconds: `retry-after`, else `x-ratelimit-reset` (epoch seconds), else an hour; at least a minute, at most a
/// day.
pub fn rate_limit(res: &reqwest::Response, now_ms: i64) -> Option<i64> {
    let header = |name: &str| {
        res.headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(|v| v.trim().to_string())
    };
    rate_limit_from(
        res.status().as_u16(),
        header("retry-after").as_deref(),
        header("x-ratelimit-remaining").as_deref(),
        header("x-ratelimit-reset").as_deref(),
        now_ms,
    )
}

/// [`rate_limit`] on plain values.
pub fn rate_limit_from(
    status: u16,
    retry_after: Option<&str>,
    remaining: Option<&str>,
    reset: Option<&str>,
    now_ms: i64,
) -> Option<i64> {
    let limited =
        status == 429 || (status == 403 && (remaining == Some("0") || retry_after.is_some()));
    if !limited {
        return None;
    }
    let from_retry = retry_after
        .and_then(|v| v.parse::<i64>().ok())
        .map(|s| s.saturating_mul(1000));
    let from_reset = reset
        .and_then(|v| v.parse::<i64>().ok())
        .map(|s| s.saturating_mul(1000).saturating_sub(now_ms));
    let wait = from_retry.or(from_reset).unwrap_or(RATE_LIMIT_DEFAULT_MS);
    Some(wait.clamp(RATE_LIMIT_MIN_MS, RATE_LIMIT_MAX_MS))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts() {
        let ok = |u: &str| host_allowed(&url::Url::parse(u).unwrap());
        assert!(ok(RELEASES_LATEST));
        assert!(ok(
            "https://github.com/Henner4746/code-autofill/releases/download/v2.0.1/update.json"
        ));
        assert!(ok("https://objects.githubusercontent.com/x"));
        assert!(ok("https://release-assets.githubusercontent.com/x"));
        assert!(!ok("http://github.com/x"));
        assert!(!ok("https://github.com.evil.example/x"));
        assert!(!ok("https://evilgithubusercontent.com/x"));
        assert!(!ok("https://example.com/x"));
        assert_eq!(Source::github().api_url, RELEASES_LATEST);
        assert!(Source::github().strict);
    }

    #[test]
    fn rate_limits() {
        let now = 1_800_000_000_000;
        assert_eq!(rate_limit_from(200, None, None, None, now), None);
        assert_eq!(rate_limit_from(403, None, Some("12"), None, now), None);
        assert_eq!(rate_limit_from(404, Some("5"), None, None, now), None);
        assert_eq!(
            rate_limit_from(429, Some("120"), None, None, now),
            Some(120_000)
        );
        assert_eq!(
            rate_limit_from(429, None, None, None, now),
            Some(RATE_LIMIT_DEFAULT_MS)
        );
        assert_eq!(
            rate_limit_from(403, None, Some("0"), Some("1800000600"), now),
            Some(600_000)
        );
        assert_eq!(
            rate_limit_from(403, Some("1"), None, None, now),
            Some(RATE_LIMIT_MIN_MS)
        );
        assert_eq!(
            rate_limit_from(429, Some("999999999"), None, None, now),
            Some(RATE_LIMIT_MAX_MS)
        );
    }
}
