//! Trust rules for automatic updates of the PC companion and the GitHub-distributed Android APK.
//!
//! Every published GitHub release carries `update.json` and `update.json.sig`. The manifest names the release's
//! version and, per platform, the file name, size and SHA-256 of the file to install:
//!
//! ```json
//! {
//!   "schema": 1,
//!   "version": "2.0.1",
//!   "released": "2026-12-04T12:00:00Z",
//!   "files": {
//!     "android": { "name": "codehop-2.0.1.apk", "size": 123, "sha256": "<64 hex>", "versionCode": 5 },
//!     "companion-windows-x64": { "name": "codehop-companion.exe", "size": 456, "sha256": "<64 hex>" }
//!   }
//! }
//! ```
//!
//! `update.json.sig` is the standard Base64 of the 64-byte Ed25519 signature over the exact bytes of `update.json`,
//! made by the release workflow with the secret `CODEHOP_UPDATE_SIGNING_KEY` (see `rust/crates/codehop-release`).
//!
//! An updater (the companion, the Android app) downloads both files, calls [`verify_manifest`] (signature by one of
//! [`TRUSTED_KEYS`] first, then the shape), asks [`is_newer`] whether the manifest's version is an update for the
//! running one, downloads the file of its platform while feeding every chunk to a [`Sha256Check`], and installs the
//! file only when [`Sha256Check::finish`] accepts it. [`check_due`] and [`jitter_ms`] decide when to look again.
//!
//! Like the rest of the crate this module does no I/O and reads no clock or random source: time and the jitter seed
//! are passed in.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fmt;

use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The Ed25519 public keys whose signatures on `update.json` are accepted. A list, so a new key can be added in one
/// release and the old one removed in a later one.
///
/// The key in use was generated on 2026-12-04 with `codehop-release keygen` (see "Update signing key" in
/// `docs/maintainers/releasing.md`); its private half exists only as the `CODEHOP_UPDATE_SIGNING_KEY` secret of the
/// repository's `release` environment and in the maintainer's offline backup.
/// Base64: `d5cpUQADxqhn1BjatB6mw2657m4sgqtIRygyDS8W0cc=`
pub const TRUSTED_KEYS: &[[u8; 32]] = &[[
    0x77, 0x97, 0x29, 0x51, 0x00, 0x03, 0xc6, 0xa8, 0x67, 0xd4, 0x18, 0xda, 0xb4, 0x1e, 0xa6, 0xc3,
    0x6e, 0xb9, 0xee, 0x6e, 0x2c, 0x82, 0xab, 0x48, 0x47, 0x28, 0x32, 0x0d, 0x2f, 0x16, 0xd1, 0xc7,
]];

/// The manifest format this code understands.
pub const SCHEMA: u64 = 1;

/// File key of the Windows companion (`codehop-companion.exe`, x86-64).
pub const COMPANION_WINDOWS_X64: &str = "companion-windows-x64";

/// File key of the Android APK as published on GitHub (the signed one only).
pub const ANDROID: &str = "android";

/// Manifests larger than this are refused before the signature is checked; updaters can cap the download with it.
pub const MAX_MANIFEST_BYTES: usize = 64 * 1024;

/// Largest file size a manifest may announce (1 GiB). The real files are a few megabytes.
pub const MAX_FILE_BYTES: u64 = 1 << 30;

/// Suggested time between two update checks: one day.
pub const CHECK_INTERVAL_MS: i64 = 24 * 60 * 60 * 1000;

/// Suggested largest jitter added to [`CHECK_INTERVAL_MS`]: two hours, so installs do not all ask GitHub at once.
pub const CHECK_JITTER_MS: i64 = 2 * 60 * 60 * 1000;

/// The signed release manifest (`update.json`). Field names in JSON as in the module documentation; unknown fields
/// are ignored, so a later schema-1 manifest may add some without breaking older installs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// Always [`SCHEMA`].
    pub schema: u64,
    /// The release version, a SemVer 2.0 version without a leading `v` (`"2.0.1"`, `"2.1.0-rc.1"`).
    pub version: String,
    /// When the release was built, RFC 3339 in UTC (`"2026-12-04T12:00:00Z"`).
    pub released: String,
    /// The files of the release by platform key ([`COMPANION_WINDOWS_X64`], [`ANDROID`]); sorted by key in JSON.
    pub files: BTreeMap<String, FileEntry>,
}

/// One file of a release.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    /// The asset name on the GitHub release; a plain file name (letters, digits, `.`, `_`, `+`, `-`), never a path.
    pub name: String,
    /// Size in bytes, 1 to [`MAX_FILE_BYTES`].
    pub size: u64,
    /// SHA-256 of the file, 64 lower-case hex digits.
    pub sha256: String,
    /// Android only (required there): the APK's `versionCode`, 1 to `i32::MAX`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_code: Option<u64>,
}

/// What is wrong with a file entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileProblem {
    /// The platform key is not lower-case letters, digits and `-`.
    Key,
    /// The file name is empty, too long, or not a plain file name.
    Name,
    /// The size is 0 or above [`MAX_FILE_BYTES`].
    Size,
    /// The SHA-256 is not 64 lower-case hex digits.
    Sha256,
    /// The Android entry has no `versionCode`, or a `versionCode` is out of range.
    VersionCode,
}

/// Why a manifest or a downloaded file was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateError {
    /// [`TRUSTED_KEYS`] (or the keys passed in) is empty: updates are not set up in this build.
    NoTrustedKey,
    /// The manifest is larger than [`MAX_MANIFEST_BYTES`].
    TooLarge,
    /// The signature file is not Base64 of 64 bytes.
    SignatureFormat,
    /// No trusted key made this signature over these bytes.
    BadSignature,
    /// Signed, but not a manifest object (the serde message).
    Json(String),
    /// A schema other than [`SCHEMA`].
    Schema(u64),
    /// `version` is not a SemVer 2.0 version.
    Version(String),
    /// `released` is not an RFC 3339 time in UTC.
    Released(String),
    /// The manifest lists no files.
    NoFiles,
    /// A file entry is malformed.
    File {
        /// The platform key of the entry.
        key: String,
        /// What is wrong with it.
        problem: FileProblem,
    },
    /// The expected hash passed to [`Sha256Check::finish`] is not 64 hex digits.
    ExpectedHash,
    /// The downloaded file has another size than the manifest says.
    SizeMismatch {
        /// Size in the manifest.
        expected: u64,
        /// Bytes received.
        actual: u64,
    },
    /// The downloaded file has another SHA-256 than the manifest says.
    HashMismatch,
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoTrustedKey => f.write_str("no update signing key is built in"),
            Self::TooLarge => write!(f, "update manifest larger than {MAX_MANIFEST_BYTES} bytes"),
            Self::SignatureFormat => f.write_str("update signature is not Base64 of 64 bytes"),
            Self::BadSignature => f.write_str("update manifest is not signed by a trusted key"),
            Self::Json(e) => write!(f, "update manifest is malformed: {e}"),
            Self::Schema(s) => write!(f, "update manifest schema {s} is not supported"),
            Self::Version(v) => write!(f, "update manifest version {v:?} is not a SemVer version"),
            Self::Released(r) => {
                write!(f, "update manifest release time {r:?} is not RFC 3339 UTC")
            }
            Self::NoFiles => f.write_str("update manifest lists no files"),
            Self::File { key, problem } => {
                write!(
                    f,
                    "update manifest entry {key:?} has a malformed {problem:?}"
                )
            }
            Self::ExpectedHash => f.write_str("expected SHA-256 is not 64 hex digits"),
            Self::SizeMismatch { expected, actual } => {
                write!(f, "downloaded file has {actual} bytes, expected {expected}")
            }
            Self::HashMismatch => f.write_str("downloaded file does not match its SHA-256"),
        }
    }
}

impl std::error::Error for UpdateError {}

/// Checks `update.json` against [`TRUSTED_KEYS`] and returns the manifest.
///
/// `json` are the exact bytes downloaded, `sig_b64` the content of `update.json.sig` (standard Base64; surrounding
/// whitespace and a trailing newline are ignored). The signature is checked before the JSON is parsed; it must come
/// from one of the keys (strict RFC 8032 verification, which refuses weak keys and non-canonical signatures). Then
/// the manifest must have schema 1, a SemVer version, an RFC 3339 UTC release time and at least one well-formed file
/// entry ([`Manifest::validate`]).
pub fn verify_manifest(json: &[u8], sig_b64: &str) -> Result<Manifest, UpdateError> {
    verify_manifest_with(json, sig_b64, TRUSTED_KEYS)
}

/// [`verify_manifest`] with the trusted keys passed in (tests, `codehop-release verify`).
pub fn verify_manifest_with(
    json: &[u8],
    sig_b64: &str,
    keys: &[[u8; 32]],
) -> Result<Manifest, UpdateError> {
    if keys.is_empty() {
        return Err(UpdateError::NoTrustedKey);
    }
    if json.len() > MAX_MANIFEST_BYTES {
        return Err(UpdateError::TooLarge);
    }
    let sig_bytes: [u8; 64] = crate::b64::decode(sig_b64.trim())
        .and_then(|b| b.try_into().ok())
        .ok_or(UpdateError::SignatureFormat)?;
    let sig = Signature::from_bytes(&sig_bytes);
    let trusted = keys.iter().any(|key| {
        VerifyingKey::from_bytes(key).is_ok_and(|vk| vk.verify_strict(json, &sig).is_ok())
    });
    if !trusted {
        return Err(UpdateError::BadSignature);
    }
    let manifest: Manifest =
        serde_json::from_slice(json).map_err(|e| UpdateError::Json(e.to_string()))?;
    manifest.validate()?;
    Ok(manifest)
}

impl Manifest {
    /// Checks the shape: schema, version, release time, at least one file, every file entry (see [`FileEntry`]).
    /// [`verify_manifest`] calls it; `codehop-release` calls it before printing a manifest.
    pub fn validate(&self) -> Result<(), UpdateError> {
        if self.schema != SCHEMA {
            return Err(UpdateError::Schema(self.schema));
        }
        if !is_valid_version(&self.version) {
            return Err(UpdateError::Version(self.version.clone()));
        }
        if self.released_ms().is_none() {
            return Err(UpdateError::Released(self.released.clone()));
        }
        if self.files.is_empty() {
            return Err(UpdateError::NoFiles);
        }
        for (key, entry) in &self.files {
            if let Some(problem) = entry_problem(key, entry) {
                return Err(UpdateError::File {
                    key: key.clone(),
                    problem,
                });
            }
        }
        Ok(())
    }

    /// The entry for a platform key ([`COMPANION_WINDOWS_X64`], [`ANDROID`]).
    pub fn file(&self, key: &str) -> Option<&FileEntry> {
        self.files.get(key)
    }

    /// `released` as epoch milliseconds; `None` if it is not RFC 3339 with a `Z` (UTC) zone.
    pub fn released_ms(&self) -> Option<i64> {
        let r = self.released.as_str();
        if !(r.ends_with('Z') || r.ends_with('z')) {
            return None;
        }
        crate::mail::parse_rfc3339_ms(r)
    }
}

fn entry_problem(key: &str, entry: &FileEntry) -> Option<FileProblem> {
    let key_ok = key.len() <= 64
        && key
            .bytes()
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && key
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-');
    if !key_ok {
        return Some(FileProblem::Key);
    }
    if !is_plain_file_name(&entry.name) {
        return Some(FileProblem::Name);
    }
    if entry.size == 0 || entry.size > MAX_FILE_BYTES {
        return Some(FileProblem::Size);
    }
    let hash_ok = entry.sha256.len() == 64
        && entry
            .sha256
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c));
    if !hash_ok {
        return Some(FileProblem::Sha256);
    }
    match entry.version_code {
        Some(code) if code == 0 || code > i32::MAX as u64 => return Some(FileProblem::VersionCode),
        None if key == ANDROID => return Some(FileProblem::VersionCode),
        _ => {}
    }
    None
}

/// A plain file name an updater may save under in its own folder: 1 to 128 ASCII letters, digits, `.`, `_`, `+`
/// and `-`, starting with a letter or digit and not ending with `.`. So no path separators (`/`, `\`), no drive
/// or stream colon, no `..`, no spaces and no control characters.
pub fn is_plain_file_name(name: &str) -> bool {
    let b = name.as_bytes();
    !b.is_empty()
        && b.len() <= 128
        && b[0].is_ascii_alphanumeric()
        && b[b.len() - 1] != b'.'
        && b.iter()
            .all(|&c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'+' | b'-'))
}

/// A SemVer 2.0 version (`MAJOR.MINOR.PATCH`, optional `-pre.release` and `+build`), parsed for comparison.
#[derive(Debug, PartialEq, Eq)]
struct Version<'a> {
    core: [u64; 3],
    pre: Vec<&'a str>,
}

impl<'a> Version<'a> {
    fn parse(s: &'a str) -> Option<Self> {
        if s.len() > 128 {
            return None;
        }
        let (rest, build) = match s.split_once('+') {
            Some((rest, build)) => (rest, Some(build)),
            None => (s, None),
        };
        let build_ok = build.is_none_or(|b| {
            b.split('.')
                .all(|id| !id.is_empty() && id.bytes().all(ident_char))
        });
        if !build_ok {
            return None;
        }
        let (core, pre) = match rest.split_once('-') {
            Some((core, pre)) => (core, Some(pre)),
            None => (rest, None),
        };
        let mut parts = core.split('.');
        let mut numbers = [0u64; 3];
        for n in &mut numbers {
            *n = numeric(parts.next()?)?;
        }
        if parts.next().is_some() {
            return None;
        }
        let pre: Vec<&str> = match pre {
            Some(pre) => pre.split('.').collect(),
            None => Vec::new(),
        };
        for id in &pre {
            if id.is_empty() || !id.bytes().all(ident_char) {
                return None;
            }
            if id.bytes().all(|c| c.is_ascii_digit()) {
                numeric(id)?;
            }
        }
        Some(Version { core: numbers, pre })
    }

    /// SemVer precedence; build metadata is not part of it.
    fn precedence(&self, other: &Self) -> Ordering {
        self.core
            .cmp(&other.core)
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => {
                    for (a, b) in self.pre.iter().zip(&other.pre) {
                        let ord = match (a.parse::<u64>(), b.parse::<u64>()) {
                            (Ok(x), Ok(y)) => x.cmp(&y),
                            (Ok(_), Err(_)) => Ordering::Less,
                            (Err(_), Ok(_)) => Ordering::Greater,
                            (Err(_), Err(_)) => a.cmp(b),
                        };
                        if ord != Ordering::Equal {
                            return ord;
                        }
                    }
                    self.pre.len().cmp(&other.pre.len())
                }
            })
    }
}

fn ident_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'-'
}

/// A numeric identifier: digits, no leading zero (except "0" itself), fits in u64.
fn numeric(s: &str) -> Option<u64> {
    if s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit()) || (s.len() > 1 && s.starts_with('0'))
    {
        return None;
    }
    s.parse().ok()
}

/// Whether `version` is a SemVer 2.0 version (no leading `v`).
pub fn is_valid_version(version: &str) -> bool {
    Version::parse(version).is_some()
}

/// Whether `candidate` is an update for an install of `current` (both SemVer 2.0, no leading `v`).
///
/// `true` only if `candidate` has higher SemVer precedence than `current`. Equal versions (also ones that differ in
/// build metadata only) are not newer, nor is a lower one (no downgrade). A pre-release candidate is never offered
/// to a stable install; a pre-release install is offered newer pre-releases and stable releases. `false` when either
/// version does not parse.
pub fn is_newer(current: &str, candidate: &str) -> bool {
    let (Some(cur), Some(cand)) = (Version::parse(current), Version::parse(candidate)) else {
        return false;
    };
    if !cand.pre.is_empty() && cur.pre.is_empty() {
        return false;
    }
    cand.precedence(&cur) == Ordering::Greater
}

/// SHA-256 and byte count of a download, fed chunk by chunk.
#[derive(Clone, Debug, Default)]
pub struct Sha256Check {
    hasher: Sha256,
    len: u64,
}

impl Sha256Check {
    /// An empty check.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds the next chunk of the file.
    pub fn update(&mut self, chunk: &[u8]) {
        self.hasher.update(chunk);
        self.len += chunk.len() as u64;
    }

    /// Bytes fed so far; an updater can stop a download as soon as this exceeds the expected size.
    pub fn len(&self) -> u64 {
        self.len
    }

    /// Whether nothing was fed yet.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Accepts the file if it has exactly `expected_size` bytes and the SHA-256 `expected_hex` (64 hex digits,
    /// either case). [`UpdateError::SizeMismatch`] is reported before [`UpdateError::HashMismatch`].
    pub fn finish(self, expected_hex: &str, expected_size: u64) -> Result<(), UpdateError> {
        let expected = hex_decode_32(expected_hex).ok_or(UpdateError::ExpectedHash)?;
        if self.len != expected_size {
            return Err(UpdateError::SizeMismatch {
                expected: expected_size,
                actual: self.len,
            });
        }
        if self.hasher.finalize().as_slice() != expected {
            return Err(UpdateError::HashMismatch);
        }
        Ok(())
    }

    /// [`Sha256Check::finish`] with the size and hash of a manifest entry.
    pub fn finish_entry(self, entry: &FileEntry) -> Result<(), UpdateError> {
        self.finish(&entry.sha256, entry.size)
    }
}

fn hex_decode_32(hex: &str) -> Option<[u8; 32]> {
    let b = hex.as_bytes();
    if b.len() != 64 {
        return None;
    }
    let nibble = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = (nibble(b[2 * i])? << 4) | nibble(b[2 * i + 1])?;
    }
    Some(out)
}

/// Lower-case hex of the SHA-256 of `bytes` (the form manifests carry).
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut check = Sha256::new();
    check.update(bytes);
    check
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Whether the next update check is due: `interval_ms` or more have passed since `last_check_ms`. Also due when
/// there was no check yet (`last_check_ms <= 0`), when the last check lies in the future (the clock was set back)
/// and when `interval_ms <= 0`.
pub fn check_due(now_ms: i64, last_check_ms: i64, interval_ms: i64) -> bool {
    last_check_ms <= 0
        || last_check_ms > now_ms
        || now_ms.saturating_sub(last_check_ms) >= interval_ms
}

/// A deterministic jitter in `0..max_ms` from `seed` (SplitMix64), so installs spread their checks; `0` when
/// `max_ms <= 0`. The caller picks the seed (for example random bytes saved once per install, or the start time) and
/// adds the result to the interval: `check_due(now, last, CHECK_INTERVAL_MS + jitter_ms(seed, CHECK_JITTER_MS))`.
pub fn jitter_ms(seed: u64, max_ms: i64) -> i64 {
    if max_ms <= 0 {
        return 0;
    }
    let mut z = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    (z % max_ms as u64) as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    const SEED: [u8; 32] = [7; 32];
    const OTHER_SEED: [u8; 32] = [9; 32];

    fn key(seed: &[u8; 32]) -> SigningKey {
        SigningKey::from_bytes(seed)
    }

    fn public(seed: &[u8; 32]) -> [u8; 32] {
        key(seed).verifying_key().to_bytes()
    }

    fn b64(bytes: &[u8]) -> String {
        const STD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let b = [
                chunk[0],
                *chunk.get(1).unwrap_or(&0),
                *chunk.get(2).unwrap_or(&0),
            ];
            let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
            for i in 0..4 {
                if i <= chunk.len() {
                    out.push(char::from(STD[((n >> (18 - 6 * i)) & 63) as usize]));
                } else {
                    out.push('=');
                }
            }
        }
        out
    }

    fn sign(seed: &[u8; 32], json: &[u8]) -> String {
        b64(&key(seed).sign(json).to_bytes())
    }

    const HASH: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

    fn manifest_json(version: &str) -> String {
        format!(
            r#"{{
  "schema": 1,
  "version": "{version}",
  "released": "2026-12-04T12:00:00Z",
  "files": {{
    "android": {{ "name": "codehop-{version}.apk", "size": 4, "sha256": "{HASH}", "versionCode": 5 }},
    "companion-windows-x64": {{ "name": "codehop-companion.exe", "size": 4, "sha256": "{HASH}" }}
  }}
}}
"#
        )
    }

    fn verify(json: &str) -> Result<Manifest, UpdateError> {
        verify_manifest_with(
            json.as_bytes(),
            &sign(&SEED, json.as_bytes()),
            &[public(&SEED)],
        )
    }

    #[test]
    fn valid_signature() {
        let json = manifest_json("2.0.1");
        let sig = sign(&SEED, json.as_bytes());
        let m =
            verify_manifest_with(json.as_bytes(), &format!("{sig}\n"), &[public(&SEED)]).unwrap();
        assert_eq!(m.version, "2.0.1");
        assert_eq!(m.released_ms(), Some(1_796_385_600_000));
        let apk = m.file(ANDROID).unwrap();
        assert_eq!(apk.name, "codehop-2.0.1.apk");
        assert_eq!(apk.version_code, Some(5));
        let exe = m.file(COMPANION_WINDOWS_X64).unwrap();
        assert_eq!(
            (exe.size, exe.sha256.as_str(), exe.version_code),
            (4, HASH, None)
        );
        // Any key of the list may have signed it (key rotation)
        let both = [public(&OTHER_SEED), public(&SEED)];
        assert!(verify_manifest_with(json.as_bytes(), &sig, &both).is_ok());
    }

    #[test]
    fn wrong_key() {
        let json = manifest_json("2.0.1");
        let sig = sign(&OTHER_SEED, json.as_bytes());
        assert_eq!(
            verify_manifest_with(json.as_bytes(), &sig, &[public(&SEED)]),
            Err(UpdateError::BadSignature)
        );
    }

    #[test]
    fn no_trusted_key() {
        let json = manifest_json("2.0.1");
        let sig = sign(&SEED, json.as_bytes());
        assert_eq!(
            verify_manifest_with(json.as_bytes(), &sig, &[]),
            Err(UpdateError::NoTrustedKey)
        );
        if TRUSTED_KEYS.is_empty() {
            assert_eq!(
                verify_manifest(json.as_bytes(), &sig),
                Err(UpdateError::NoTrustedKey)
            );
        }
    }

    #[test]
    fn trusted_keys_are_valid_points() {
        for k in TRUSTED_KEYS {
            assert!(VerifyingKey::from_bytes(k).is_ok_and(|vk| !vk.is_weak()));
        }
    }

    #[test]
    fn tampered_byte() {
        let json = manifest_json("2.0.1");
        let sig = sign(&SEED, json.as_bytes());
        let keys = [public(&SEED)];
        let mut bytes = json.clone().into_bytes();
        bytes[30] ^= 1;
        assert_eq!(
            verify_manifest_with(&bytes, &sig, &keys),
            Err(UpdateError::BadSignature)
        );
        // A trailing byte, as a re-encoding or an editor would add
        let mut longer = json.clone().into_bytes();
        longer.push(b'\n');
        assert_eq!(
            verify_manifest_with(&longer, &sig, &keys),
            Err(UpdateError::BadSignature)
        );
        // A flipped bit in the signature
        let mut raw = key(&SEED).sign(json.as_bytes()).to_bytes();
        raw[10] ^= 0x80;
        assert_eq!(
            verify_manifest_with(json.as_bytes(), &b64(&raw), &keys),
            Err(UpdateError::BadSignature)
        );
    }

    #[test]
    fn signature_format() {
        let json = manifest_json("2.0.1");
        let keys = [public(&SEED)];
        for sig in ["", "not base64!", &b64(&[0u8; 63]), &b64(&[0u8; 65])] {
            assert_eq!(
                verify_manifest_with(json.as_bytes(), sig, &keys),
                Err(UpdateError::SignatureFormat),
                "{sig:?}"
            );
        }
    }

    #[test]
    fn too_large() {
        let mut json = manifest_json("2.0.1");
        json.push_str(&" ".repeat(MAX_MANIFEST_BYTES));
        assert_eq!(verify(&json), Err(UpdateError::TooLarge));
    }

    #[test]
    fn wrong_schema() {
        let json = manifest_json("2.0.1").replace("\"schema\": 1", "\"schema\": 2");
        assert_eq!(verify(&json), Err(UpdateError::Schema(2)));
        let json = manifest_json("2.0.1").replace("\"schema\": 1,", "");
        assert!(matches!(verify(&json), Err(UpdateError::Json(_))));
        assert!(matches!(verify("[1, 2]"), Err(UpdateError::Json(_))));
    }

    #[test]
    fn bad_version_and_time() {
        for v in [
            "v2.0.1",
            "2.0",
            "2.0.1.1",
            "02.0.1",
            "2.0.1-",
            "2.0.1-rc..1",
            "2.0.1-01",
            "2.0.1 ",
        ] {
            assert_eq!(
                verify(&manifest_json(v).replace(&format!("codehop-{v}.apk"), "codehop.apk")),
                Err(UpdateError::Version(v.to_string()))
            );
        }
        for r in ["2026-12-04T12:00:00+01:00", "2026-12-04", "yesterday"] {
            let json = manifest_json("2.0.1").replace("2026-12-04T12:00:00Z", r);
            assert_eq!(verify(&json), Err(UpdateError::Released(r.to_string())));
        }
        assert!(verify(&manifest_json("2.1.0-rc.1+build.7")).is_ok());
    }

    #[test]
    fn no_files() {
        let json = r#"{"schema":1,"version":"2.0.1","released":"2026-12-04T12:00:00Z","files":{}}"#;
        assert_eq!(verify(json), Err(UpdateError::NoFiles));
    }

    fn entry_error(field: &str, value: &str) -> Result<Manifest, UpdateError> {
        let json = manifest_json("2.0.1").replace(
            "\"name\": \"codehop-companion.exe\"",
            &format!("\"name\": \"codehop-companion.exe\", \"{field}\": {value}"),
        );
        verify(&json)
    }

    #[test]
    fn malformed_names() {
        for name in [
            "",
            ".",
            "..",
            "../codehop-companion.exe",
            "..\\codehop-companion.exe",
            "dir/codehop-companion.exe",
            "C:codehop.exe",
            "codehop.exe:stream",
            "codehop companion.exe",
            ".hidden",
            "codehop.exe.",
            "codehop\u{0}.exe",
            "codehöp.exe",
        ] {
            let json = manifest_json("2.0.1").replace(
                "\"codehop-companion.exe\"",
                &serde_json::to_string(name).unwrap(),
            );
            assert_eq!(
                verify(&json),
                Err(UpdateError::File {
                    key: COMPANION_WINDOWS_X64.into(),
                    problem: FileProblem::Name
                }),
                "{name:?}"
            );
        }
        let long = "a".repeat(129);
        assert!(!is_plain_file_name(&long));
        assert!(is_plain_file_name(&long[..128]));
        assert!(is_plain_file_name("codehop-2.1.0-rc.1+7.apk"));
    }

    #[test]
    fn malformed_entries() {
        let problem = |r: Result<Manifest, UpdateError>| match r {
            Err(UpdateError::File { problem, .. }) => Some(problem),
            _ => None,
        };
        // Changes the companion entry only: both entries get `to`, then the first one (android) gets `from` back
        let exe = |from: &str, to: &str| {
            verify(
                &manifest_json("2.0.1")
                    .replacen(from, to, 2)
                    .replacen(to, from, 1),
            )
        };
        assert_eq!(
            problem(exe("\"size\": 4", "\"size\": 0")),
            Some(FileProblem::Size)
        );
        assert_eq!(
            problem(exe("\"size\": 4", "\"size\": 1073741825")),
            Some(FileProblem::Size)
        );
        assert_eq!(
            problem(exe(HASH, &HASH.to_uppercase())),
            Some(FileProblem::Sha256)
        );
        assert_eq!(problem(exe(HASH, &HASH[..63])), Some(FileProblem::Sha256));
        assert_eq!(
            problem(entry_error("versionCode", "0")),
            Some(FileProblem::VersionCode)
        );
        assert_eq!(
            problem(entry_error("versionCode", "2147483648")),
            Some(FileProblem::VersionCode)
        );
        assert!(entry_error("versionCode", "3").is_ok());
        // The Android entry needs its versionCode
        let json = manifest_json("2.0.1").replace(", \"versionCode\": 5", "");
        assert_eq!(
            verify(&json),
            Err(UpdateError::File {
                key: ANDROID.into(),
                problem: FileProblem::VersionCode
            })
        );
        // Keys are lower-case platform names
        let json = manifest_json("2.0.1").replace("\"companion-windows-x64\"", "\"Companion/x64\"");
        assert_eq!(problem(verify(&json)), Some(FileProblem::Key));
        // Unknown fields are ignored (later schema-1 additions)
        assert!(entry_error("arch", "\"x86_64\"").is_ok());
    }

    #[test]
    fn downgrade_equal_and_prerelease() {
        // Newer
        assert!(is_newer("2.0.0", "2.0.1"));
        assert!(is_newer("2.0.9", "2.1.0"));
        assert!(is_newer("2.9.9", "10.0.0"));
        // Downgrade and equal
        assert!(!is_newer("2.0.1", "2.0.0"));
        assert!(!is_newer("2.10.0", "2.9.0"));
        assert!(!is_newer("2.0.1", "2.0.1"));
        assert!(!is_newer("2.0.1", "2.0.1+build.5"));
        // A pre-release is never offered to a stable install, not even a higher one
        assert!(!is_newer("2.0.1", "2.1.0-rc.1"));
        assert!(!is_newer("2.0.1", "2.0.1-rc.1"));
        // A pre-release install gets newer pre-releases and the release
        assert!(is_newer("2.1.0-rc.1", "2.1.0-rc.2"));
        assert!(is_newer("2.1.0-rc.2", "2.1.0"));
        assert!(is_newer("2.1.0-rc.1", "2.2.0-beta"));
        assert!(!is_newer("2.1.0-rc.2", "2.1.0-rc.1"));
        assert!(!is_newer("2.1.0", "2.1.0-rc.9"));
        // SemVer precedence of pre-release identifiers
        let order = [
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-alpha.beta",
            "1.0.0-beta",
            "1.0.0-beta.2",
            "1.0.0-beta.11",
            "1.0.0-rc.1",
            "1.0.0",
        ];
        for pair in order.windows(2) {
            assert!(is_newer(pair[0], pair[1]), "{} < {}", pair[0], pair[1]);
            assert!(!is_newer(pair[1], pair[0]), "{} > {}", pair[1], pair[0]);
        }
        // Unparseable versions are never newer
        assert!(!is_newer("2.0.0", "v2.0.1"));
        assert!(!is_newer("garbage", "2.0.1"));
        assert!(!is_newer("2.0.0", "99999999999999999999.0.0"));
    }

    #[test]
    fn hash_check() {
        let mut check = Sha256Check::new();
        assert!(check.is_empty());
        check.update(b"te");
        check.update(b"st");
        assert_eq!(check.len(), 4);
        assert_eq!(check.clone().finish(HASH, 4), Ok(()));
        assert_eq!(check.clone().finish(&HASH.to_uppercase(), 4), Ok(()));
        assert_eq!(sha256_hex(b"test"), HASH);
        let entry = FileEntry {
            name: "codehop-companion.exe".into(),
            size: 4,
            sha256: HASH.into(),
            version_code: None,
        };
        assert_eq!(check.clone().finish_entry(&entry), Ok(()));
        assert_eq!(
            check.clone().finish("zz", 4),
            Err(UpdateError::ExpectedHash)
        );
    }

    #[test]
    fn hash_mismatch() {
        let mut check = Sha256Check::new();
        check.update(b"tesT");
        assert_eq!(check.finish(HASH, 4), Err(UpdateError::HashMismatch));
    }

    #[test]
    fn size_mismatch() {
        let mut check = Sha256Check::new();
        check.update(b"test!");
        assert_eq!(
            check.finish(HASH, 4),
            Err(UpdateError::SizeMismatch {
                expected: 4,
                actual: 5
            })
        );
        let mut check = Sha256Check::new();
        check.update(b"tes");
        assert_eq!(
            check.finish(HASH, 4),
            Err(UpdateError::SizeMismatch {
                expected: 4,
                actual: 3
            })
        );
    }

    #[test]
    fn schedule() {
        let day = CHECK_INTERVAL_MS;
        let now = 1_796_385_600_000;
        assert!(check_due(now, 0, day));
        assert!(!check_due(now, now - day + 1, day));
        assert!(check_due(now, now - day, day));
        assert!(check_due(now, now + 1, day), "clock set back");
        assert!(check_due(now, now, 0));
        for seed in [0, 1, 42, u64::MAX] {
            let j = jitter_ms(seed, CHECK_JITTER_MS);
            assert!((0..CHECK_JITTER_MS).contains(&j));
            assert_eq!(j, jitter_ms(seed, CHECK_JITTER_MS), "deterministic");
        }
        assert_ne!(jitter_ms(1, CHECK_JITTER_MS), jitter_ms(2, CHECK_JITTER_MS));
        assert_eq!(jitter_ms(5, 0), 0);
        assert_eq!(jitter_ms(5, -3), 0);
    }
}
