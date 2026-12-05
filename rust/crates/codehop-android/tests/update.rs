//! The APK updater against a local fake of the GitHub API (`releases/latest`, release assets, a redirect to a
//! download host as GitHub's CDN does), with manifests signed by a test key.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use codehop_android::update::{
    ReadyUpdate, UpdateCheckError, UpdateOutcome, Updater, clear_update_downloads,
    verify_update_file,
};
use codehop_core::update::sha256_hex;
use ed25519_dalek::{Signer, SigningKey};

// ---------------------------------------------------------------------------------------------- Fake GitHub

#[derive(Clone, Debug)]
struct Request {
    path: String,
    headers: HashMap<String, String>,
}

struct Response {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Response {
    fn ok(body: impl Into<Vec<u8>>) -> Self {
        Response {
            status: 200,
            headers: Vec::new(),
            body: body.into(),
        }
    }

    fn status(status: u16) -> Self {
        Response {
            status,
            headers: Vec::new(),
            body: b"{\"message\":\"x\"}".to_vec(),
        }
    }

    fn header(mut self, k: &str, v: &str) -> Self {
        self.headers.push((k.into(), v.into()));
        self
    }
}

type Handler = dyn Fn(&Request) -> Response + Send + Sync;

/// A tiny HTTP/1.1 server on 127.0.0.1: one request per connection, every request recorded.
struct Server {
    base: String,
    requests: Arc<Mutex<Vec<Request>>>,
}

impl Server {
    fn start(handler: impl Fn(&Request) -> Response + Send + Sync + 'static) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let handler: Arc<Handler> = Arc::new(handler);
        let log = requests.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let handler = handler.clone();
                let log = log.clone();
                thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 {
                        return;
                    }
                    let path = line.split_whitespace().nth(1).unwrap_or("").to_string();
                    let mut headers = HashMap::new();
                    loop {
                        let mut h = String::new();
                        if reader.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" {
                            break;
                        }
                        if let Some((k, v)) = h.split_once(':') {
                            headers.insert(k.trim().to_lowercase(), v.trim().to_string());
                        }
                    }
                    let req = Request { path, headers };
                    log.lock().unwrap().push(req.clone());
                    let resp = handler(&req);
                    let mut head = format!(
                        "HTTP/1.1 {} X\r\nContent-Length: {}\r\nConnection: close\r\n",
                        resp.status,
                        resp.body.len()
                    );
                    for (k, v) in &resp.headers {
                        head.push_str(&format!("{k}: {v}\r\n"));
                    }
                    head.push_str("\r\n");
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(&resp.body);
                });
            }
        });
        Server { base, requests }
    }

    fn requests(&self) -> Vec<Request> {
        self.requests.lock().unwrap().clone()
    }

    fn paths(&self) -> Vec<String> {
        self.requests().into_iter().map(|r| r.path).collect()
    }
}

// ---------------------------------------------------------------------------------------------- Releases

const LATEST: &str = "/repos/Henner4746/code-autofill/releases/latest";
const ASSETS: &str = "/repos/Henner4746/code-autofill/releases/assets/";
const MANIFEST_ID: u64 = 101;
const SIG_ID: u64 = 102;
const APK_ID: u64 = 103;
const CDN: &str = "/cdn/codehop.apk";

const TEST_SEED: [u8; 32] = [7; 32];
const OTHER_SEED: [u8; 32] = [8; 32];

fn test_key() -> [u8; 32] {
    SigningKey::from_bytes(&TEST_SEED)
        .verifying_key()
        .to_bytes()
}

fn b64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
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
                out.push(A[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn sign(seed: &[u8; 32], json: &[u8]) -> String {
    b64(&SigningKey::from_bytes(seed).sign(json).to_bytes()) + "\n"
}

/// One published release as the fake serves it; tests change fields to break it in one place.
#[derive(Clone)]
struct Release {
    version: String,
    version_code: Option<u64>,
    apk: Vec<u8>,
    /// The bytes the asset download really serves (defaults to `apk`).
    served: Option<Vec<u8>>,
    /// Signs the manifest; `OTHER_SEED` is not trusted.
    seed: [u8; 32],
    /// Changes the manifest after it was signed.
    tamper: bool,
    with_manifest: bool,
    /// Lists the APK in the manifest (only when signed with the release key).
    with_android: bool,
    /// The APK download answers with a redirect to the "CDN", as GitHub does.
    redirect: bool,
}

impl Release {
    fn new(version: &str, version_code: u64) -> Self {
        Release {
            version: version.into(),
            version_code: Some(version_code),
            apk: (0..200_000u32).map(|i| (i * 7 % 251) as u8).collect(),
            served: None,
            seed: TEST_SEED,
            tamper: false,
            with_manifest: true,
            with_android: true,
            redirect: true,
        }
    }

    fn apk_name(&self) -> String {
        format!("codehop-{}.apk", self.version)
    }

    fn manifest(&self) -> Vec<u8> {
        let mut android = serde_json::json!({
            "name": self.apk_name(),
            "size": self.apk.len(),
            "sha256": sha256_hex(&self.apk),
        });
        if let Some(vc) = self.version_code {
            android["versionCode"] = vc.into();
        }
        let mut files = serde_json::json!({
            "companion-windows-x64": {
                "name": "codehop-companion.exe",
                "size": 10,
                "sha256": sha256_hex(b"0123456789"),
            }
        });
        if self.with_android {
            files["android"] = android;
        }
        serde_json::to_vec(&serde_json::json!({
            "schema": 1,
            "version": self.version,
            "released": "2026-12-04T12:00:00Z",
            "files": files,
        }))
        .unwrap()
    }

    fn release_json(&self) -> String {
        let mut assets = vec![
            serde_json::json!({"id": APK_ID, "name": self.apk_name(), "size": self.apk.len()}),
            serde_json::json!({"id": 104, "name": "codehop-companion.exe", "size": 10}),
        ];
        if self.with_manifest {
            assets.push(serde_json::json!({"id": MANIFEST_ID, "name": "update.json", "size": 1}));
            assets.push(serde_json::json!({"id": SIG_ID, "name": "update.json.sig", "size": 1}));
        }
        serde_json::json!({
            "tag_name": format!("v{}", self.version),
            "draft": false,
            "prerelease": false,
            "assets": assets,
        })
        .to_string()
    }

    fn serve(self) -> Server {
        let manifest = self.manifest();
        let sig = sign(&self.seed, &manifest);
        let manifest = if self.tamper {
            String::from_utf8(manifest)
                .unwrap()
                .replace("\"schema\":1", "\"schema\":1,\"note\":\"x\"")
                .into_bytes()
        } else {
            manifest
        };
        let served = self.served.clone().unwrap_or_else(|| self.apk.clone());
        let release = self.release_json();
        let redirect = self.redirect;
        Server::start(move |r| {
            let p = r.path.as_str();
            if p == LATEST {
                return Response::ok(release.clone());
            }
            if p == CDN {
                return Response::ok(served.clone());
            }
            match p.strip_prefix(ASSETS).and_then(|id| id.parse::<u64>().ok()) {
                Some(MANIFEST_ID) => Response::ok(manifest.clone()),
                Some(SIG_ID) => Response::ok(sig.clone()),
                Some(APK_ID) if redirect => Response::status(302).header("Location", CDN),
                Some(APK_ID) => Response::ok(served.clone()),
                _ => Response::status(404),
            }
        })
    }
}

// ---------------------------------------------------------------------------------------------- Helpers

static DIRS: AtomicUsize = AtomicUsize::new(0);

/// An empty download folder of its own per test.
fn temp_dir() -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "codehop-update-test-{}-{}",
        std::process::id(),
        DIRS.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn files_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

fn updater(server: &Server, version: &str, version_code: i64) -> Updater {
    Updater::with_keys(&server.base, version, version_code, &[test_key()])
}

fn check(
    server: &Server,
    version: &str,
    version_code: i64,
    dir: &Path,
) -> Result<UpdateOutcome, UpdateCheckError> {
    updater(server, version, version_code).check(dir.to_string_lossy().into_owned())
}

fn ready(outcome: UpdateOutcome) -> ReadyUpdate {
    match outcome {
        UpdateOutcome::Ready { update } => update,
        other => panic!("expected Ready, got {other:?}"),
    }
}

fn assert_no_download(server: &Server) {
    assert!(
        !server
            .paths()
            .iter()
            .any(|p| p == CDN || p.ends_with(&APK_ID.to_string())),
        "{:?}",
        server.paths()
    );
}

// ---------------------------------------------------------------------------------------------- Tests

#[test]
fn newer_release_is_downloaded_and_verified() {
    let release = Release::new("2.0.1", 5);
    let apk = release.apk.clone();
    let server = release.serve();
    let dir = temp_dir();
    std::fs::write(dir.join("codehop-2.0.0.apk"), b"stale").unwrap();
    std::fs::write(dir.join("codehop-2.0.1.apk.part"), b"half").unwrap();

    let u = ready(check(&server, "2.0.0", 4, &dir).unwrap());
    assert_eq!(u.version, "2.0.1");
    assert_eq!(u.version_code, 5);
    assert_eq!(u.size, apk.len() as i64);
    assert_eq!(u.sha256, sha256_hex(&apk));
    assert!(u.downloaded);
    assert_eq!(Path::new(&u.path), dir.join("codehop-2.0.1.apk"));
    assert_eq!(std::fs::read(&u.path).unwrap(), apk);
    // Stale downloads and the old partial file are gone
    assert_eq!(files_in(&dir), vec!["codehop-2.0.1.apk"]);
    assert!(verify_update_file(u.path.clone(), u.sha256.clone(), u.size));

    // Every request starts at the API, with the app's user agent; the APK came through the redirect
    let reqs = server.requests();
    assert_eq!(
        reqs.iter().map(|r| r.path.as_str()).collect::<Vec<_>>(),
        vec![
            LATEST.to_string(),
            format!("{ASSETS}{MANIFEST_ID}"),
            format!("{ASSETS}{SIG_ID}"),
            format!("{ASSETS}{APK_ID}"),
            CDN.to_string(),
        ]
    );
    for r in &reqs {
        assert_eq!(r.headers["user-agent"], "codehop-android/2.0.0");
        assert!(!r.headers.contains_key("authorization"));
    }
    assert_eq!(reqs[0].headers["accept"], "application/vnd.github+json");
    assert_eq!(reqs[3].headers["accept"], "application/octet-stream");
}

#[test]
fn a_verified_download_is_used_again() {
    let server = Release::new("2.0.1", 5).serve();
    let dir = temp_dir();
    let first = ready(check(&server, "2.0.0", 4, &dir).unwrap());
    let before = server.paths().len();
    let second = ready(check(&server, "2.0.0", 4, &dir).unwrap());
    assert!(!second.downloaded);
    assert_eq!(second.path, first.path);
    // Release and manifest only, no APK
    assert_eq!(server.paths().len() - before, 3);

    // A damaged file is replaced by a new download
    std::fs::write(&first.path, b"damaged").unwrap();
    assert!(!verify_update_file(
        first.path.clone(),
        first.sha256.clone(),
        first.size
    ));
    let third = ready(check(&server, "2.0.0", 4, &dir).unwrap());
    assert!(third.downloaded);
    assert!(verify_update_file(third.path, third.sha256, third.size));
}

#[test]
fn same_or_older_release_is_up_to_date() {
    let server = Release::new("2.0.1", 5).serve();
    let dir = temp_dir();
    std::fs::write(dir.join("codehop-2.0.1.apk"), b"installed meanwhile").unwrap();
    assert_eq!(
        check(&server, "2.0.1", 5, &dir).unwrap(),
        UpdateOutcome::UpToDate {
            latest: "2.0.1".into()
        }
    );
    // The old download is not needed any more
    assert_eq!(files_in(&dir), Vec::<String>::new());
    assert_eq!(
        check(&server, "2.1.0", 9, &dir).unwrap(),
        UpdateOutcome::UpToDate {
            latest: "2.0.1".into()
        }
    );
    // A pre-release install gets the release of the same version
    assert_eq!(
        check(&server, "2.0.1-rc.1", 4, &dir).map(|o| matches!(o, UpdateOutcome::Ready { .. })),
        Ok(true)
    );
    let older = Release::new("1.2.0", 3).serve();
    assert_eq!(
        check(&older, "2.0.0", 4, &temp_dir()).unwrap(),
        UpdateOutcome::UpToDate {
            latest: "1.2.0".into()
        }
    );
    assert_no_download(&older);
}

#[test]
fn version_code_must_be_higher() {
    let mut r = Release::new("2.0.1", 4);
    r.redirect = false;
    let server = r.serve();
    let dir = temp_dir();
    assert_eq!(
        check(&server, "2.0.0", 4, &dir),
        Err(UpdateCheckError::VersionCode {
            offered: 4,
            installed: 4
        })
    );
    assert_eq!(
        check(&server, "2.0.0", 7, &dir),
        Err(UpdateCheckError::VersionCode {
            offered: 4,
            installed: 7
        })
    );
    assert_no_download(&server);
    assert_eq!(files_in(&dir), Vec::<String>::new());
}

#[test]
fn manifest_without_version_code_is_untrusted() {
    let mut r = Release::new("2.0.1", 5);
    r.version_code = None;
    let server = r.serve();
    assert!(matches!(
        check(&server, "2.0.0", 4, &temp_dir()),
        Err(UpdateCheckError::Untrusted { .. })
    ));
    assert_no_download(&server);
}

#[test]
fn bad_signature_is_refused() {
    let mut r = Release::new("2.0.1", 5);
    r.seed = OTHER_SEED;
    let server = r.serve();
    let dir = temp_dir();
    match check(&server, "2.0.0", 4, &dir) {
        Err(UpdateCheckError::Untrusted { reason }) => {
            assert!(reason.contains("not signed by a trusted key"), "{reason}")
        }
        other => panic!("{other:?}"),
    }
    assert_no_download(&server);
    assert_eq!(files_in(&dir), Vec::<String>::new());
}

#[test]
fn manifest_changed_after_signing_is_refused() {
    let mut r = Release::new("2.0.1", 5);
    r.tamper = true;
    let server = r.serve();
    assert!(matches!(
        check(&server, "2.0.0", 4, &temp_dir()),
        Err(UpdateCheckError::Untrusted { .. })
    ));
    assert_no_download(&server);
}

#[test]
fn the_real_keys_refuse_a_test_signature() {
    let server = Release::new("2.0.1", 5).serve();
    let u = Updater::new(server.base.clone(), "2.0.0".into(), 4);
    assert!(matches!(
        u.check(temp_dir().to_string_lossy().into_owned()),
        Err(UpdateCheckError::Untrusted { .. })
    ));
    assert_no_download(&server);
}

#[test]
fn hash_mismatch_leaves_nothing() {
    let mut r = Release::new("2.0.1", 5);
    let mut served = r.apk.clone();
    served[1000] ^= 1;
    r.served = Some(served);
    let server = r.serve();
    let dir = temp_dir();
    match check(&server, "2.0.0", 4, &dir) {
        Err(UpdateCheckError::Download { reason }) => {
            assert!(reason.contains("SHA-256"), "{reason}")
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(files_in(&dir), Vec::<String>::new());
}

#[test]
fn size_mismatch_leaves_nothing() {
    for served in [
        // Longer: stopped as soon as it passes the signed size
        {
            let mut a = Release::new("2.0.1", 5).apk;
            a.extend_from_slice(&[0; 100_000]);
            a
        },
        // Shorter
        Release::new("2.0.1", 5).apk[..1000].to_vec(),
    ] {
        let mut r = Release::new("2.0.1", 5);
        r.served = Some(served);
        let server = r.serve();
        let dir = temp_dir();
        match check(&server, "2.0.0", 4, &dir) {
            Err(UpdateCheckError::Download { reason }) => {
                assert!(reason.contains("expected"), "{reason}")
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(files_in(&dir), Vec::<String>::new());
    }
}

#[test]
fn rate_limit_is_reported() {
    let server = Server::start(|_| {
        Response::status(403)
            .header("x-ratelimit-limit", "60")
            .header("x-ratelimit-remaining", "0")
            .header("x-ratelimit-reset", "1796003600")
    });
    assert_eq!(
        check(&server, "2.0.0", 4, &temp_dir()),
        Err(UpdateCheckError::RateLimited {
            reset_at: Some(1_796_003_600_000)
        })
    );
    let server = Server::start(|_| Response::status(429));
    assert_eq!(
        check(&server, "2.0.0", 4, &temp_dir()),
        Err(UpdateCheckError::RateLimited { reset_at: None })
    );
    // Also on an asset download
    let release = Release::new("2.0.1", 5).release_json();
    let server = Server::start(move |r| {
        if r.path == LATEST {
            Response::ok(release.clone())
        } else {
            Response::status(429).header("retry-after", "60")
        }
    });
    assert!(matches!(
        check(&server, "2.0.0", 4, &temp_dir()),
        Err(UpdateCheckError::RateLimited { reset_at: Some(_) })
    ));
}

#[test]
fn other_answers() {
    let server = Server::start(|_| Response::status(404));
    assert_eq!(
        check(&server, "2.0.0", 4, &temp_dir()),
        Err(UpdateCheckError::NoRelease)
    );
    let server = Server::start(|_| Response::status(503));
    assert_eq!(
        check(&server, "2.0.0", 4, &temp_dir()),
        Err(UpdateCheckError::Http { status: 503 })
    );
    let server = Server::start(|_| Response::ok("<html>"));
    assert!(matches!(
        check(&server, "2.0.0", 4, &temp_dir()),
        Err(UpdateCheckError::Network { .. })
    ));
}

#[test]
fn release_without_manifest_or_apk() {
    let mut r = Release::new("2.0.1", 5);
    r.with_manifest = false;
    let server = r.serve();
    assert_eq!(
        check(&server, "2.0.0", 4, &temp_dir()),
        Err(UpdateCheckError::NoManifest {
            tag: "v2.0.1".into()
        })
    );

    let mut r = Release::new("2.0.1", 5);
    r.with_android = false;
    let server = r.serve();
    assert_eq!(
        check(&server, "2.0.0", 4, &temp_dir()),
        Ok(UpdateOutcome::NoApk {
            version: "2.0.1".into()
        })
    );
    assert_no_download(&server);
}

#[test]
fn network_error_is_reported() {
    // A port nobody listens on
    let port = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let u = Updater::with_keys(
        &format!("http://127.0.0.1:{port}/"),
        "2.0.0",
        4,
        &[test_key()],
    );
    assert!(matches!(
        u.check(temp_dir().to_string_lossy().into_owned()),
        Err(UpdateCheckError::Network { .. })
    ));
}

#[test]
fn cancelled_check_stops() {
    let server = Release::new("2.0.1", 5).serve();
    let u = updater(&server, "2.0.0", 4);
    u.cancel();
    let dir = temp_dir();
    assert_eq!(
        u.check(dir.to_string_lossy().into_owned()),
        Err(UpdateCheckError::Cancelled)
    );
    assert!(server.paths().is_empty());
    assert_eq!(files_in(&dir), Vec::<String>::new());
}

#[test]
fn clearing_downloads() {
    let dir = temp_dir();
    std::fs::write(dir.join("codehop-2.0.1.apk"), b"x").unwrap();
    std::fs::write(dir.join("codehop-2.0.2.apk.part"), b"x").unwrap();
    clear_update_downloads(dir.to_string_lossy().into_owned());
    assert_eq!(files_in(&dir), Vec::<String>::new());
    // A missing folder is fine
    clear_update_downloads(dir.join("missing").to_string_lossy().into_owned());
    assert!(!verify_update_file(
        dir.join("missing.apk").to_string_lossy().into_owned(),
        sha256_hex(b""),
        1
    ));
}
