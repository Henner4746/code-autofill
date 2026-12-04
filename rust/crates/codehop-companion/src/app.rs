//! `codehop-companion` (run): the companion itself (port of companion/src/index.js), with the self-update.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use tokio::sync::{mpsc, oneshot};

use crate::config;
use crate::ingest;
use crate::log::Log;
use crate::server::{self, Client, ServerDeps, ServerOptions};
use crate::sources::gmail::{GmailOptions, start_gmail};
use crate::sources::msauth::{AUTHORITY, DpapiCache, MsalTokens};
use crate::sources::outlook::{GRAPH, OutlookOptions, start_outlook};
use crate::sources::{OnMessage, Source};
use crate::store::CodeStore;
use crate::t;
use crate::update::{self, Handoff, Updater, swap::SystemRelauncher};

/// Nudges within this many milliseconds of the previous one are ignored.
const NUDGE_GAP_MS: i64 = 2000;

/// Where services.local.json is looked for: next to the program, then in the data directory.
pub fn services_local_files() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(PathBuf::from))
    {
        v.push(dir.join("services.local.json"));
    }
    v.push(config::data_dir().join("services.local.json"));
    v
}

/// How the server and the sources of one round ended.
enum Ended {
    /// Ctrl+C or a start failure: exit with this code.
    Exit(i32),
    /// An update swapped the program files; server and sources are stopped, the port is free.
    Update(Handoff, String, u16),
}

/// Runs the companion until Ctrl+C or until an update has started the new version. Returns the process exit code.
///
/// After an update that did not come up (see [`crate::update`]) the files are back to this version and the server
/// and the sources start again in this process.
pub async fn run(log: Log) -> i32 {
    let updated_from = std::env::var(update::swap::UPDATED_FROM_ENV)
        .ok()
        .filter(|v| !v.is_empty());
    if let Some(from) = &updated_from {
        log.info(t!(
            "update.startedAfterUpdate",
            from = from,
            version = update::VERSION
        ));
    }
    let mut port_just_freed = updated_from.is_some();
    loop {
        match run_round(&log, port_just_freed).await {
            Ended::Exit(code) => return code,
            Ended::Update(handoff, host, port) => {
                let args: Vec<OsString> = std::env::args_os().skip(1).collect();
                let cwd =
                    std::env::current_dir().unwrap_or_else(|_| handoff.paths.dir().to_path_buf());
                let relauncher = SystemRelauncher { host, port };
                if update::relaunch(
                    &handoff,
                    &relauncher,
                    &args,
                    &cwd,
                    &update::state::path(),
                    &crate::store::system_clock(),
                    &log,
                    update::READY_TIMEOUT,
                )
                .await
                {
                    return 0;
                }
                port_just_freed = true;
            }
        }
    }
}

/// Binds the server; when the port was just given up by another process (an update), retries for up to 20 seconds
/// while it is still in use.
async fn start_server(
    opts: ServerOptions,
    deps: ServerDeps,
    retry: bool,
) -> std::io::Result<server::Server> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        match server::start(opts.clone(), deps.clone()).await {
            Err(e)
                if retry
                    && e.kind() == std::io::ErrorKind::AddrInUse
                    && tokio::time::Instant::now() < deadline =>
            {
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            r => return r,
        }
    }
}

async fn run_round(log: &Log, port_just_freed: bool) -> Ended {
    let log = log.clone();
    let start_ms = crate::util::now_ms();
    let cfg = match config::load() {
        Ok(c) => c,
        Err(e) => {
            log.error(format!("{}: {e}", config::config_path().display()));
            return Ended::Exit(1);
        }
    };
    ingest::load_services(&services_local_files(), &log);
    let store = Arc::new(CodeStore::default());

    let on_message: OnMessage = {
        let store = store.clone();
        let log = log.clone();
        Arc::new(move |m| {
            ingest::ingest(&store, &m, &log);
        })
    };

    let mut sources: Vec<Arc<dyn Source>> = Vec::new();
    // The DPAPI secrets are read only when Gmail needs its app password
    let gmail_wanted = cfg.gmail_enabled() && !cfg.gmail_user().is_empty();
    let password = if gmail_wanted {
        match crate::secrets::read_secrets() {
            Ok(s) => crate::secrets::gmail_app_password(&s),
            Err(e) => {
                log.error(format!("{}: {e}", crate::secrets::SECRETS_FILE));
                return Ended::Exit(1);
            }
        }
    } else {
        None
    };
    match password {
        Some(pw) if gmail_wanted => sources.push(Arc::new(start_gmail(GmailOptions::gmail(
            &cfg.gmail_user(),
            &pw,
            on_message.clone(),
            log.clone(),
        )))),
        _ => log.info(t!("index.gmailNotSetUp")),
    }

    let client_id = cfg.outlook_client_id();
    if cfg.outlook_enabled() && !client_id.is_empty() {
        sources.push(Arc::new(start_outlook(OutlookOptions {
            poll_seconds: cfg.outlook_poll_seconds(),
            burst_seconds: cfg.burst_seconds(),
            burst_interval_seconds: cfg.burst_interval_seconds(),
            on_message: on_message.clone(),
            log: log.clone(),
            tokens: Arc::new(MsalTokens::new(&client_id, AUTHORITY, Arc::new(DpapiCache))),
            graph: GRAPH.to_string(),
        })));
    } else {
        log.info(t!("index.outlookNotSetUp"));
    }

    let sources = Arc::new(sources);
    let last_nudge = Arc::new(Mutex::new(0i64));
    let on_nudge = {
        let sources = sources.clone();
        let log = log.clone();
        let last_nudge = last_nudge.clone();
        Arc::new(move |_client: Client, hostname: &str| {
            let now = crate::util::now_ms();
            {
                let mut last = last_nudge.lock().unwrap();
                if now - *last < NUDGE_GAP_MS {
                    return;
                }
                *last = now;
            }
            let host = if hostname.is_empty() { "?" } else { hostname };
            log.info(t!("index.nudge", host = host));
            for s in sources.iter() {
                s.nudge();
            }
        })
    };
    let status = {
        let sources = sources.clone();
        let store = store.clone();
        Arc::new(move || {
            let list = sources
                .iter()
                .flat_map(|s| s.status())
                .map(|s| s.json())
                .collect();
            server::status_json(list, store.recent().len())
        })
    };

    let Some(port) = cfg.port() else {
        log.error(t!("doctor.config.badPort", port = cfg.port_text()));
        return Ended::Exit(1);
    };

    // The updater: a code that waits (unused and not expired), or a nudge within the burst window (an OTP field
    // is open and a client waits for its code), postpones an install
    let busy: update::BusyFn = {
        let store = store.clone();
        let last_nudge = last_nudge.clone();
        let window_ms = (cfg.burst_seconds().max(0.0) * 1000.0) as i64;
        Arc::new(move || {
            let nudged = *last_nudge.lock().unwrap();
            store.recent().iter().any(|c| !c.used)
                || (nudged > 0 && crate::util::now_ms() - nudged < window_ms.max(NUDGE_GAP_MS))
        })
    };
    let updater = Updater::new(
        update::Settings::for_this_install(&cfg, start_ms),
        crate::store::system_clock(),
        busy,
        log.clone(),
    );
    let (update_tx, update_rx) = mpsc::channel::<update::Request>(4);
    let (handoff_tx, mut handoff_rx) = oneshot::channel::<Handoff>();
    let updater_task = tokio::spawn(updater.run(update_rx, handoff_tx));
    let on_update: server::UpdateFn = Arc::new(move || {
        let tx = update_tx.clone();
        Box::pin(async move {
            let (reply_tx, reply_rx) = oneshot::channel();
            let failed = || {
                json!({ "ok": true, "current": update::VERSION, "result": "failed", "latest": null,
                        "reason": "the updater is not running" })
            };
            if tx.send(update::Request { reply: reply_tx }).await.is_err() {
                return failed();
            }
            reply_rx
                .await
                .map(|r| r.json())
                .unwrap_or_else(|_| failed())
        })
    });
    let opts = ServerOptions {
        host: cfg.host(),
        port,
        extension_token: cfg.extension_token(),
        phone_token: cfg.phone_token(),
        sms_hmac_secret: cfg.sms_hmac_secret(),
        now: crate::store::system_clock(),
    };
    let deps = ServerDeps {
        store,
        on_nudge,
        status,
        on_update: Some(on_update),
        log: log.clone(),
    };
    let host = cfg.host();
    let server = match start_server(opts, deps, port_just_freed).await {
        Ok(s) => s,
        Err(e) => {
            if e.kind() == std::io::ErrorKind::AddrInUse {
                // A second instance (or another program) on the port: one clear line
                log.error(t!("server.portInUse", port = port));
            } else {
                log.error(format!("{} {e}", t!("server.error")));
            }
            updater_task.abort();
            for s in sources.iter() {
                s.stop();
            }
            return Ended::Exit(1);
        }
    };
    log.info(t!("index.config", path = config::config_path().display()));

    let ended = tokio::select! {
        _ = tokio::signal::ctrl_c() => Ended::Exit(0),
        Ok(handoff) = &mut handoff_rx => {
            Ended::Update(handoff, crate::doctor::probe_host(&host), port)
        }
    };
    updater_task.abort();
    for s in sources.iter() {
        s.stop();
    }
    server.stop().await;
    ended
}
