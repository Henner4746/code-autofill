//! The self-update against a fake GitHub release API and asset server (tests/common/fake_github.rs), with manifests
//! signed by a test key. Covers newer/equal/older releases, a bad signature, hash and size mismatches, pre-releases,
//! rate limits, the postponement while a code waits, the file swap with a fake relauncher (no real process is
//! started), the rollback and the cleanup, and `POST /api/update`.

mod common;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use codehop_companion::log::Log;
use codehop_companion::update::github::Source;
use codehop_companion::update::state::{self, State};
use codehop_companion::update::swap::{self, Child, Paths, Relauncher};
use codehop_companion::update::{
    self, Checked, Failure, Handoff, Outcome, Request, Settings, Updater,
};
use codehop_core::update::{COMPANION_WINDOWS_X64, UpdateError};
use common::fake_github::{FakeGitHub, TestKey, manifest};
use common::{EXT, EXT_ORIGIN, PHONE, Start, get, post_json, start};
use serde_json::json;
use tokio::sync::{mpsc, oneshot};

const OLD: &[u8] = b"companion 2.0.0";
const NEW: &[u8] = b"companion 2.0.1, a little longer";

struct Env {
    dir: PathBuf,
    paths: Paths,
    gh: FakeGitHub,
    key: TestKey,
    busy: Arc<AtomicBool>,
}

impl Env {
    async fn new() -> Env {
        let dir = std::env::temp_dir().join(format!(
            "codehop-update-test-{}",
            codehop_companion::util::random_token(6)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let paths = Paths::for_exe(&dir.join("codehop-companion.exe"));
        std::fs::write(&paths.exe, OLD).unwrap();
        Env {
            dir,
            paths,
            gh: FakeGitHub::start().await,
            key: TestKey::new(7),
            busy: Arc::new(AtomicBool::new(false)),
        }
    }

    fn settings(&self, current: &str) -> Settings {
        Settings {
            current: current.into(),
            platform: Some(COMPANION_WINDOWS_X64),
            source: Source::local(&self.gh.api_url()),
            keys: vec![self.key.public()],
            state_path: self.dir.join("data").join(state::FILE),
            paths: Some(self.paths.clone()),
            auto: true,
            seed: 1,
        }
    }

    fn updater(&self, current: &str) -> Updater {
        let busy = self.busy.clone();
        Updater::new(
            self.settings(current),
            codehop_companion::store::system_clock(),
            Arc::new(move || busy.load(Ordering::SeqCst)),
            Log::quiet(),
        )
        .with_postpone(Duration::from_millis(50))
    }

    fn state(&self) -> State {
        state::load(&self.dir.join("data").join(state::FILE))
    }

    fn files(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(&self.dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().is_file())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Runs one cycle with a fresh request channel; returns the handoff and the reply.
async fn cycle(u: &mut Updater, manual: bool) -> (Option<Handoff>, Option<update::Reply>) {
    let (_tx, mut rx) = mpsc::channel::<Request>(1);
    let (reply_tx, reply_rx) = oneshot::channel();
    let h = u.cycle(manual, Some(reply_tx), &mut rx).await;
    (h, reply_rx.await.ok())
}

#[tokio::test]
async fn a_newer_release_is_downloaded_verified_and_swapped_in() {
    let env = Env::new().await;
    env.gh.publish(&env.key, "2.0.1", NEW);
    let mut u = env.updater("2.0.0");
    let (h, reply) = cycle(&mut u, false).await;
    let h = h.expect("handoff");
    assert_eq!(h.version, "2.0.1");
    assert_eq!(h.from, "2.0.0");
    assert_eq!(h.paths, env.paths);
    assert_eq!(reply.unwrap().result, Outcome::Installing);
    assert_eq!(std::fs::read(&env.paths.exe).unwrap(), NEW);
    assert_eq!(std::fs::read(&env.paths.old).unwrap(), OLD);
    assert!(!env.paths.new.exists());
    let st = env.state();
    assert_eq!(st.latest.as_deref(), Some("2.0.1"));
    assert_eq!(st.pending.as_deref(), Some("2.0.1"));
    assert_eq!(st.error, None);
    assert!(st.last_check > 0);
    // Only the version goes out, in the User-Agent
    let seen = env.gh.seen();
    assert_eq!(
        seen.iter().map(|s| s.path.as_str()).collect::<Vec<_>>(),
        [
            common::fake_github::LATEST,
            "/assets/update.json",
            "/assets/update.json.sig",
            "/assets/codehop-companion.exe"
        ]
    );
    assert!(
        seen.iter()
            .all(|s| s.user_agent == "codehop-companion/2.0.0")
    );
}

#[tokio::test]
async fn equal_and_older_releases_are_not_installed() {
    let env = Env::new().await;
    for (current, published) in [
        ("2.0.1", "2.0.1"),
        ("2.0.2", "2.0.1"),
        ("2.0.1+local", "2.0.1"),
    ] {
        env.gh.publish(&env.key, published, NEW);
        let mut u = env.updater(current);
        assert_eq!(
            u.check().await.unwrap(),
            Checked::UpToDate {
                latest: published.into()
            }
        );
        let (h, reply) = cycle(&mut u, true).await;
        assert!(h.is_none());
        let reply = reply.unwrap();
        assert_eq!(reply.result, Outcome::Current);
        assert_eq!(reply.latest.as_deref(), Some(published));
        assert_eq!(env.state().latest.as_deref(), Some(published));
    }
    assert_eq!(env.gh.downloads_of("codehop-companion.exe"), 0);
    assert_eq!(std::fs::read(&env.paths.exe).unwrap(), OLD);
    assert_eq!(env.files(), ["codehop-companion.exe"]);
}

#[tokio::test]
async fn a_bad_signature_is_refused_before_anything_is_downloaded() {
    let env = Env::new().await;
    // Signed by another key
    env.gh.publish(&TestKey::new(8), "2.0.1", NEW);
    let mut u = env.updater("2.0.0");
    assert_eq!(
        u.check().await,
        Err(Failure::Manifest(UpdateError::BadSignature))
    );
    // A signature over other bytes
    let m = manifest(
        "2.0.1",
        "codehop-companion.exe",
        NEW.len() as u64,
        &codehop_core::update::sha256_hex(NEW),
    );
    let mut tampered = m.clone();
    tampered.extend_from_slice(b" ");
    env.gh
        .publish_raw(env.key.sign(&m).into_bytes(), tampered, NEW.to_vec());
    let (h, reply) = cycle(&mut u, false).await;
    assert!(h.is_none());
    let reply = reply.unwrap();
    assert_eq!(reply.result, Outcome::Failed);
    assert!(
        reply
            .reason
            .unwrap()
            .contains("not signed by a trusted key")
    );
    // Garbage instead of a signature
    env.gh.publish_raw(b"not base64!".to_vec(), m, NEW.to_vec());
    assert_eq!(
        u.check().await,
        Err(Failure::Manifest(UpdateError::SignatureFormat))
    );
    assert_eq!(env.gh.downloads_of("codehop-companion.exe"), 0);
    let st = env.state();
    assert!(st.error.unwrap().contains("not signed"));
    assert_eq!(st.failures, 1);
    assert_eq!(env.files(), ["codehop-companion.exe"]);
}

#[tokio::test]
async fn a_download_with_another_hash_or_size_is_deleted() {
    let env = Env::new().await;
    let mut u = env.updater("2.0.0");
    // Same size, other bytes
    let other: Vec<u8> = NEW.iter().map(|b| b ^ 1).collect();
    let m = manifest(
        "2.0.1",
        "codehop-companion.exe",
        NEW.len() as u64,
        &codehop_core::update::sha256_hex(NEW),
    );
    env.gh
        .publish_raw(env.key.sign(&m).into_bytes(), m.clone(), other);
    let (h, reply) = cycle(&mut u, true).await;
    assert!(h.is_none());
    assert_eq!(reply.unwrap().result, Outcome::Failed);
    assert!(env.state().error.unwrap().contains("SHA-256"));
    assert_eq!(env.files(), ["codehop-companion.exe"], "no .new left");

    // More bytes than the manifest says: stopped and deleted
    let mut longer = NEW.to_vec();
    longer.extend_from_slice(b"+payload");
    env.gh
        .publish_raw(env.key.sign(&m).into_bytes(), m.clone(), longer);
    let Checked::Available(a) = u.check().await.unwrap() else {
        panic!("newer");
    };
    assert!(matches!(
        u.download(&a).await,
        Err(Failure::File(UpdateError::SizeMismatch { expected, .. })) if expected == NEW.len() as u64
    ));
    assert!(!env.paths.new.exists());

    // Fewer bytes than the manifest says
    env.gh.publish_raw(
        env.key.sign(&m).into_bytes(),
        m,
        NEW[..NEW.len() - 3].to_vec(),
    );
    assert!(matches!(
        u.download(&a).await,
        Err(Failure::File(UpdateError::SizeMismatch { .. }))
    ));
    assert_eq!(env.files(), ["codehop-companion.exe"]);
    assert_eq!(std::fs::read(&env.paths.exe).unwrap(), OLD);
}

#[tokio::test]
async fn pre_releases_are_not_offered_to_a_stable_install() {
    let env = Env::new().await;
    // A manifest with a pre-release version
    env.gh.publish(&env.key, "2.1.0-rc.1", NEW);
    let u = env.updater("2.0.0");
    assert_eq!(
        u.check().await.unwrap(),
        Checked::UpToDate {
            latest: "2.1.0-rc.1".into()
        }
    );
    // A release marked as pre-release (or a draft) by the API is not looked at at all
    env.gh.publish(&env.key, "2.0.1", NEW);
    env.gh.state.lock().unwrap().prerelease = true;
    assert_eq!(u.check().await, Err(Failure::NotStable));
    {
        let mut s = env.gh.state.lock().unwrap();
        s.prerelease = false;
        s.draft = true;
    }
    assert_eq!(u.check().await, Err(Failure::NotStable));
    // A pre-release install is offered the release
    env.gh.state.lock().unwrap().draft = false;
    assert!(matches!(
        env.updater("2.0.1-rc.2").check().await.unwrap(),
        Checked::Available(a) if a.version == "2.0.1"
    ));
    assert_eq!(env.gh.downloads_of("codehop-companion.exe"), 0);
}

#[tokio::test]
async fn a_rate_limit_is_waited_out() {
    let env = Env::new().await;
    env.gh.publish(&env.key, "2.0.1", NEW);
    let reset = codehop_companion::util::now_ms() / 1000 + 1800;
    env.gh.state.lock().unwrap().api_error = Some((
        403,
        vec![
            ("x-ratelimit-remaining".into(), "0".into()),
            ("x-ratelimit-reset".into(), reset.to_string()),
        ],
    ));
    let mut u = env.updater("2.0.0");
    assert!(matches!(
        u.check().await,
        Err(Failure::RateLimited { retry_after_ms }) if (1_700_000..=1_800_000).contains(&retry_after_ms)
    ));
    let (h, reply) = cycle(&mut u, false).await;
    assert!(h.is_none());
    assert_eq!(reply.unwrap().result, Outcome::Failed);
    let st = env.state();
    let now = codehop_companion::util::now_ms();
    assert!(st.not_before > now + 1_700_000, "{st:?}");
    assert_eq!(st.failures, 0, "a rate limit is not a failure");
    assert!(!update::due(now, &st, 1));
    assert!(!update::due(now + 1_700_000, &st, 1));
    assert!(update::due(st.not_before, &st, 1));
    assert_eq!(update::next_check_at(now, &st, 1), st.not_before);

    // 429 with Retry-After
    env.gh.state.lock().unwrap().api_error =
        Some((429, vec![("retry-after".into(), "120".into())]));
    assert_eq!(
        u.check().await,
        Err(Failure::RateLimited {
            retry_after_ms: 120_000
        })
    );
    // A plain 403 is an error, not a rate limit
    env.gh.state.lock().unwrap().api_error = Some((403, vec![]));
    assert_eq!(u.check().await, Err(Failure::Status(403)));
    assert_eq!(env.gh.downloads_of("update.json"), 0);
}

#[tokio::test]
async fn the_install_waits_while_a_code_is_waiting() {
    let env = Env::new().await;
    env.gh.publish(&env.key, "2.0.1", NEW);
    env.busy.store(true, Ordering::SeqCst);
    let mut u = env.updater("2.0.0");
    let (tx, mut rx) = mpsc::channel::<Request>(2);
    let (reply_tx, reply_rx) = oneshot::channel();
    let busy = env.busy.clone();
    let paths = env.paths.clone();
    let task = tokio::spawn(async move {
        let h = u.cycle(true, Some(reply_tx), &mut rx).await;
        (h, rx)
    });
    let reply = reply_rx.await.unwrap();
    assert_eq!(reply.result, Outcome::Postponed);
    assert_eq!(reply.latest.as_deref(), Some("2.0.1"));
    // Verified download waits; the program is untouched
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(std::fs::read(&paths.exe).unwrap(), OLD);
    assert_eq!(std::fs::read(&paths.new).unwrap(), NEW);
    assert_eq!(env.state().pending.as_deref(), Some("2.0.1"));
    // A second request meanwhile is told the same
    let (r2_tx, r2_rx) = oneshot::channel();
    tx.send(Request { reply: r2_tx }).await.unwrap();
    assert_eq!(r2_rx.await.unwrap().result, Outcome::Postponed);
    assert!(!task.is_finished());
    // The code is used: the install goes ahead
    busy.store(false, Ordering::SeqCst);
    let (h, _rx) = tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(h.unwrap().version, "2.0.1");
    assert_eq!(std::fs::read(&env.paths.exe).unwrap(), NEW);
}

#[tokio::test]
async fn a_download_changed_while_waiting_is_not_installed() {
    let env = Env::new().await;
    env.gh.publish(&env.key, "2.0.1", NEW);
    env.busy.store(true, Ordering::SeqCst);
    let mut u = env.updater("2.0.0");
    let (_tx, mut rx) = mpsc::channel::<Request>(1);
    let (reply_tx, reply_rx) = oneshot::channel();
    let task = tokio::spawn(async move { u.cycle(true, Some(reply_tx), &mut rx).await });
    assert_eq!(reply_rx.await.unwrap().result, Outcome::Postponed);
    std::fs::write(&env.paths.new, b"something else entirely!!!!!!!!!").unwrap();
    env.busy.store(false, Ordering::SeqCst);
    assert!(task.await.unwrap().is_none());
    assert_eq!(std::fs::read(&env.paths.exe).unwrap(), OLD);
    assert_eq!(env.files(), ["codehop-companion.exe"]);
    assert!(env.state().error.unwrap().contains("SHA-256"));
}

#[tokio::test]
async fn no_write_access_skips_the_update() {
    let env = Env::new().await;
    env.gh.publish(&env.key, "2.0.1", NEW);
    let mut settings = env.settings("2.0.0");
    settings.paths = Some(Paths::for_exe(&env.dir.join("missing").join("x.exe")));
    let (log, lines) = Log::capture();
    let mut u = Updater::new(
        settings,
        codehop_companion::store::system_clock(),
        Arc::new(|| false),
        log,
    );
    for _ in 0..2 {
        let (h, reply) = cycle(&mut u, false).await;
        assert!(h.is_none());
        assert_eq!(reply.unwrap().result, Outcome::Failed);
    }
    let warnings: Vec<String> = lines
        .lock()
        .unwrap()
        .iter()
        .filter(|l| l.contains("[update]"))
        .cloned()
        .collect();
    assert_eq!(warnings.len(), 1, "logged once: {warnings:?}");
    assert!(env.state().error.unwrap().starts_with("no write access"));
    assert!(
        env.gh.seen().is_empty(),
        "nothing asked without write access"
    );
}

#[tokio::test]
async fn a_rolled_back_version_is_only_retried_by_hand() {
    let env = Env::new().await;
    env.gh.publish(&env.key, "2.0.1", NEW);
    state::save(
        &env.dir.join("data").join(state::FILE),
        &State {
            rolled_back: Some("2.0.1".into()),
            ..State::default()
        },
    )
    .unwrap();
    let mut u = env.updater("2.0.0");
    let (_tx, mut rx) = mpsc::channel::<Request>(1);
    assert!(u.cycle(false, None, &mut rx).await.is_none());
    assert_eq!(env.gh.downloads_of("codehop-companion.exe"), 0);
    let (h, _) = cycle(&mut u, true).await;
    assert_eq!(h.unwrap().version, "2.0.1");
}

/// Program, arguments, working directory and the version it replaces, of one start.
type Spawned = (PathBuf, Vec<OsString>, PathBuf, String);

/// A relauncher that records the start and reports ready (or not) without starting anything.
struct FakeRelauncher {
    ready_after: Option<usize>,
    exits: bool,
    spawned: Mutex<Vec<Spawned>>,
    asked: AtomicUsize,
    killed: Arc<AtomicBool>,
    fail_spawn: bool,
}

impl FakeRelauncher {
    fn new(ready_after: Option<usize>) -> FakeRelauncher {
        FakeRelauncher {
            ready_after,
            exits: false,
            spawned: Mutex::new(Vec::new()),
            asked: AtomicUsize::new(0),
            killed: Arc::new(AtomicBool::new(false)),
            fail_spawn: false,
        }
    }
}

struct FakeChild {
    exits: bool,
    killed: Arc<AtomicBool>,
}

impl Child for FakeChild {
    fn exited(&mut self) -> bool {
        self.exits
    }
    fn kill(&mut self) {
        self.killed.store(true, Ordering::SeqCst);
    }
}

impl Relauncher for FakeRelauncher {
    fn spawn(
        &self,
        exe: &Path,
        args: &[OsString],
        cwd: &Path,
        from: &str,
    ) -> std::io::Result<Box<dyn Child>> {
        if self.fail_spawn {
            return Err(std::io::Error::other("cannot start"));
        }
        self.spawned.lock().unwrap().push((
            exe.to_path_buf(),
            args.to_vec(),
            cwd.to_path_buf(),
            from.to_string(),
        ));
        Ok(Box::new(FakeChild {
            exits: self.exits,
            killed: self.killed.clone(),
        }))
    }

    fn ready<'a>(&'a self, version: &'a str) -> codehop_companion::doctor::BoxFuture<'a, bool> {
        Box::pin(async move {
            let n = self.asked.fetch_add(1, Ordering::SeqCst) + 1;
            version == "2.0.1" && self.ready_after.is_some_and(|after| n >= after)
        })
    }
}

async fn swapped_env() -> (Env, Handoff) {
    let env = Env::new().await;
    env.gh.publish(&env.key, "2.0.1", NEW);
    let mut u = env.updater("2.0.0");
    let (h, _) = cycle(&mut u, false).await;
    (env, h.unwrap())
}

async fn relaunch(env: &Env, h: &Handoff, r: &FakeRelauncher, log: &Log) -> bool {
    let args = vec![OsString::from("run"), OsString::from("--log")];
    update::relaunch(
        h,
        r,
        &args,
        &env.dir,
        &env.dir.join("data").join(state::FILE),
        &codehop_companion::store::system_clock(),
        log,
        Duration::from_millis(600),
    )
    .await
}

#[tokio::test]
async fn the_new_version_is_started_with_the_same_arguments() {
    let (env, h) = swapped_env().await;
    let r = FakeRelauncher::new(Some(2));
    assert!(relaunch(&env, &h, &r, &Log::quiet()).await);
    let spawned = r.spawned.lock().unwrap().clone();
    assert_eq!(
        spawned,
        [(
            env.paths.exe.clone(),
            vec![OsString::from("run"), OsString::from("--log")],
            env.dir.clone(),
            "2.0.0".to_string()
        )]
    );
    assert!(!r.killed.load(Ordering::SeqCst));
    assert_eq!(std::fs::read(&env.paths.exe).unwrap(), NEW);
    let st = env.state();
    assert_eq!(st.installed.as_deref(), Some("2.0.1"));
    assert_eq!(st.pending, None);
    // The next start of the new version deletes the old file
    assert!(swap::cleanup(&env.paths));
    assert_eq!(env.files(), ["codehop-companion.exe"]);
}

#[tokio::test]
async fn a_new_version_that_does_not_answer_is_rolled_back() {
    let (env, h) = swapped_env().await;
    let r = FakeRelauncher::new(None);
    let (log, lines) = Log::capture();
    assert!(!relaunch(&env, &h, &r, &log).await);
    assert!(r.killed.load(Ordering::SeqCst));
    assert_eq!(std::fs::read(&env.paths.exe).unwrap(), OLD);
    assert!(!env.paths.old.exists());
    let st = env.state();
    assert_eq!(st.rolled_back.as_deref(), Some("2.0.1"));
    assert!(st.error.unwrap().contains("did not answer"));
    assert!(lines.lock().unwrap().iter().any(|l| l.starts_with("Error")));
    // What is left of the new version goes at the next cleanup
    assert!(swap::cleanup(&env.paths));
    assert_eq!(env.files(), ["codehop-companion.exe"]);
}

#[tokio::test]
async fn a_new_version_that_exits_or_cannot_start_is_rolled_back() {
    let (env, h) = swapped_env().await;
    let mut r = FakeRelauncher::new(None);
    r.exits = true;
    let t0 = std::time::Instant::now();
    assert!(!relaunch(&env, &h, &r, &Log::quiet()).await);
    assert!(
        t0.elapsed() < Duration::from_millis(500),
        "no waiting for the timeout"
    );
    assert!(env.state().error.unwrap().contains("exited"));
    assert_eq!(std::fs::read(&env.paths.exe).unwrap(), OLD);

    let (env, h) = swapped_env().await;
    let mut r = FakeRelauncher::new(Some(1));
    r.fail_spawn = true;
    assert!(!relaunch(&env, &h, &r, &Log::quiet()).await);
    assert!(env.state().error.unwrap().contains("cannot start"));
    assert_eq!(std::fs::read(&env.paths.exe).unwrap(), OLD);
}

#[tokio::test]
async fn cleanup_removes_leftovers() {
    let env = Env::new().await;
    std::fs::write(&env.paths.old, b"old").unwrap();
    std::fs::write(&env.paths.new, b"half a download").unwrap();
    update::cleanup_until_done(env.paths.clone()).await;
    assert_eq!(env.files(), ["codehop-companion.exe"]);
}

#[tokio::test]
async fn api_update_is_for_the_extension_on_this_pc() {
    let calls = Arc::new(AtomicUsize::new(0));
    let c = calls.clone();
    let srv = start(Start {
        on_update: Some(Arc::new(move || {
            c.fetch_add(1, Ordering::SeqCst);
            Box::pin(async {
                json!({ "ok": true, "current": "2.0.0", "result": "current", "latest": "2.0.0", "reason": null })
            })
        })),
        ..Start::default()
    })
    .await;
    let bearer = |t: &str| format!("Bearer {t}");
    let r = post_json(
        srv.port,
        "/api/update",
        &[("Authorization", &bearer(EXT))],
        "",
    )
    .await;
    assert_eq!(r.status, 200);
    assert_eq!(r.body["result"], "current");
    let r = post_json(
        srv.port,
        "/api/update",
        &[("Authorization", &bearer(EXT)), ("Origin", EXT_ORIGIN)],
        "",
    )
    .await;
    assert_eq!(r.status, 200);
    let r = post_json(
        srv.port,
        "/api/update",
        &[("Authorization", &bearer(PHONE))],
        "",
    )
    .await;
    assert_eq!(
        (r.status, r.body["error"].as_str()),
        (403, Some("extension_only"))
    );
    let r = post_json(srv.port, "/api/update", &[], "").await;
    assert_eq!(r.status, 401);
    assert_eq!(
        get(srv.port, "/api/update", &[("Authorization", &bearer(EXT))])
            .await
            .status,
        404
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    srv.stop().await;

    // Without an updater the path does not exist
    let srv = start(Start::default()).await;
    let r = post_json(
        srv.port,
        "/api/update",
        &[("Authorization", &bearer(EXT))],
        "",
    )
    .await;
    assert_eq!(
        (r.status, r.body["error"].as_str()),
        (404, Some("not_found"))
    );
    srv.stop().await;
}

#[tokio::test]
async fn health_reports_the_version() {
    let srv = start(Start::default()).await;
    assert_eq!(
        codehop_companion::doctor::health_version("127.0.0.1", srv.port)
            .await
            .as_deref(),
        Some(env!("CARGO_PKG_VERSION"))
    );
    srv.stop().await;
}

#[test]
fn reply_json_shape() {
    let r = update::Reply {
        result: Outcome::Postponed,
        latest: Some("2.0.1".into()),
        reason: None,
    };
    assert_eq!(
        r.json(),
        json!({ "ok": true, "current": update::VERSION, "result": "postponed", "latest": "2.0.1", "reason": null })
    );
}
