//! `codehop-companion` (run): the companion itself (port of companion/src/index.js).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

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

/// Runs the companion until Ctrl+C. Returns the process exit code.
pub async fn run(log: Log) -> i32 {
    let cfg = match config::load() {
        Ok(c) => c,
        Err(e) => {
            log.error(format!("{}: {e}", config::config_path().display()));
            return 1;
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
                return 1;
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
        return 1;
    };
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
        log: log.clone(),
    };
    let server = match server::start(opts, deps).await {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            // A second instance (or another program) on the port: one clear line
            log.error(t!("server.portInUse", port = port));
            return 1;
        }
        Err(e) => {
            log.error(format!("{} {e}", t!("server.error")));
            return 1;
        }
    };
    log.info(t!("index.config", path = config::config_path().display()));

    let _ = tokio::signal::ctrl_c().await;
    for s in sources.iter() {
        s.stop();
    }
    server.stop().await;
    0
}
