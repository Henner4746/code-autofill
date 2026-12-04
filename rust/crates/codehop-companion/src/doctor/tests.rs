//! Port of companion/test/doctor.test.js. Every system probe is a fake here, so nothing on this machine is read or
//! touched and no network is used.
//!
//! The language lock is a std mutex held across awaits on purpose: each test runs on its own current-thread runtime.
#![allow(clippy::await_holding_lock)]

use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::json;

use super::*;
use crate::i18n::{Lang, set_lang};

const EXT: &str = "ext-secret-token-0123456789";
const PHONE: &str = "phone-secret-token-0123456789";
const APP_PASSWORD: &str = "abcd efgh ijkl mnop";
const CLIENT_ID: &str = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0";

const NETSTAT_EN: &str = "
Active Connections

  Proto  Local Address          Foreign Address        State
  TCP    0.0.0.0:135            0.0.0.0:0              LISTENING
  TCP    0.0.0.0:47823          0.0.0.0:0              LISTENING
  TCP    127.0.0.1:47823        127.0.0.1:53211        ESTABLISHED
  TCP    192.168.1.20:47823     192.168.1.50:41234     ESTABLISHED
  TCP    [::]:47823             [::]:0                 LISTENING
  UDP    0.0.0.0:47823          *:*
";
const NETSTAT_DE: &str = "
Aktive Verbindungen

  Proto  Lokale Adresse         Remoteadresse          Status
  TCP    127.0.0.1:47823        0.0.0.0:0              ABHÖREN
  TCP    127.0.0.1:478230       0.0.0.0:0              ABHÖREN
";

/// Fake probes for a healthy Windows setup with Gmail and Outlook.
struct Fake {
    windows: bool,
    config: Option<String>,
    files: Vec<(&'static str, Result<String, ()>)>,
    health: bool,
    netstat: String,
    tasks: Vec<&'static str>,
    rules: Vec<(&'static str, (u32, u32))>,
    rules_fail: bool,
    imap: bool,
    tls: bool,
    calls_firewall: AtomicUsize,
    calls_imap: AtomicUsize,
    calls_tls: AtomicUsize,
    update_state: Option<String>,
}

fn healthy() -> Fake {
    Fake {
        windows: true,
        config: Some(
            json!({
                "port": 47823, "host": "0.0.0.0", "tokens": { "extension": EXT, "phone": PHONE },
                "gmail": { "enabled": true, "user": "someone@gmail.com" },
                "outlook": { "enabled": true, "clientId": CLIENT_ID },
            })
            .to_string(),
        ),
        files: vec![
            (
                "secrets.bin",
                Ok(json!({ "gmailAppPassword": APP_PASSWORD }).to_string()),
            ),
            (
                "msal-cache.bin",
                Ok(json!({
                    "Account": { "a": { "username": "someone@outlook.com" } },
                    "RefreshToken": { "r": { "secret": "refresh-secret-xyz" } },
                })
                .to_string()),
            ),
        ],
        health: true,
        netstat: NETSTAT_EN.into(),
        tasks: vec!["Codehop"],
        rules: vec![("Codehop companion", (1, 1))],
        rules_fail: false,
        imap: true,
        tls: true,
        calls_firewall: AtomicUsize::new(0),
        calls_imap: AtomicUsize::new(0),
        calls_tls: AtomicUsize::new(0),
        update_state: None,
    }
}

impl Probes for Fake {
    fn windows(&self) -> bool {
        self.windows
    }
    fn version(&self) -> String {
        "2.0.0-dev".into()
    }
    fn read_config(&self) -> std::io::Result<Option<String>> {
        Ok(self.config.clone())
    }
    fn decrypt_file(&self, file: &str) -> std::io::Result<Option<String>> {
        match self.files.iter().find(|(f, _)| *f == file) {
            None => Ok(None),
            Some((_, Ok(s))) => Ok(Some(s.clone())),
            Some((_, Err(()))) => Err(std::io::Error::other("The data is invalid.")),
        }
    }
    fn health<'a>(&'a self, _: &'a str, _: u16) -> BoxFuture<'a, bool> {
        Box::pin(async move { self.health })
    }
    fn netstat(&self) -> BoxFuture<'_, std::io::Result<String>> {
        Box::pin(async move { Ok(self.netstat.clone()) })
    }
    fn task_exists<'a>(&'a self, name: &'a str) -> BoxFuture<'a, bool> {
        Box::pin(async move { self.tasks.contains(&name) })
    }
    fn firewall_rule<'a>(&'a self, name: &'a str) -> BoxFuture<'a, Option<(u32, u32)>> {
        Box::pin(async move {
            self.calls_firewall.fetch_add(1, Ordering::SeqCst);
            if self.rules_fail {
                return None;
            }
            Some(
                self.rules
                    .iter()
                    .find(|(n, _)| *n == name)
                    .map(|(_, r)| *r)
                    .unwrap_or((0, 0)),
            )
        })
    }
    fn imap_reachable<'a>(&'a self, _: &'a str) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            self.calls_imap.fetch_add(1, Ordering::SeqCst);
            self.imap
        })
    }
    fn update_state(&self) -> Option<String> {
        self.update_state.clone()
    }
    fn tls_reachable<'a>(&'a self, _: &'a str) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            self.calls_tls.fetch_add(1, Ordering::SeqCst);
            self.tls
        })
    }
}

fn statuses(r: &[Check]) -> Vec<Status> {
    r.iter().map(|c| c.status).collect()
}

/// Language-dependent tests hold the i18n test lock and switch to English.
fn english() -> std::sync::MutexGuard<'static, ()> {
    let g = crate::i18n::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    set_lang(Lang::En);
    g
}

fn has(report: &str, needle: &str) -> bool {
    report.contains(needle)
}

#[test]
fn format_result_status_words_and_hint() {
    let _g = english();
    let r = |status, hint: Option<&str>| Check {
        status,
        text: "x".into(),
        hint: hint.map(str::to_string),
    };
    assert_eq!(
        format_result(&Check {
            text: "Node".into(),
            ..r(Status::Ok, Some("ignored"))
        }),
        "OK    Node"
    );
    assert_eq!(
        format_result(&Check {
            text: "No task".into(),
            ..r(Status::Warn, Some("Run it"))
        }),
        "WARN  No task\n      Fix: Run it"
    );
    assert_eq!(
        format_result(&Check {
            text: "Down".into(),
            ..r(Status::Fail, None)
        }),
        "FAIL  Down"
    );
    set_lang(Lang::De);
    assert_eq!(
        format_result(&r(Status::Fail, Some("y"))),
        "FAIL  x\n      Lösung: y"
    );
    set_lang(Lang::En);
}

#[test]
fn summarize_exit_code() {
    let c = |s| Check {
        status: s,
        text: String::new(),
        hint: None,
    };
    assert_eq!(
        summarize(&[c(Status::Ok), c(Status::Warn)]),
        Summary {
            ok: 1,
            warn: 1,
            fail: 0,
            exit_code: 0
        }
    );
    assert_eq!(
        summarize(&[c(Status::Ok), c(Status::Fail), c(Status::Fail)]),
        Summary {
            ok: 1,
            warn: 0,
            fail: 2,
            exit_code: 1
        }
    );
    assert_eq!(summarize(&[]).exit_code, 0);
    assert_eq!(
        [Status::Ok, Status::Warn, Status::Fail].map(Status::word),
        ["OK", "WARN", "FAIL"]
    );
}

#[test]
fn format_report_plain_ascii() {
    let _g = english();
    let mk = |s, t: &str, h: Option<&str>| Check {
        status: s,
        text: t.into(),
        hint: h.map(str::to_string),
    };
    let report = format_report(&[
        mk(Status::Ok, "a", None),
        mk(Status::Warn, "b", Some("c")),
        mk(Status::Fail, "d", Some("e")),
    ]);
    assert_eq!(
        report,
        [
            "Codehop doctor - read-only self-check (changes nothing)",
            "",
            "OK    a",
            "WARN  b",
            "      Fix: c",
            "FAIL  d",
            "      Fix: e",
            "",
            "1 OK, 1 WARN, 1 FAIL"
        ]
        .join("\n")
    );
    assert!(
        report
            .bytes()
            .all(|b| b == b'\n' || (0x20..0x7f).contains(&b))
    );
}

#[test]
fn check_config_cases() {
    let _g = english();
    let f = "C:/x/config.json";
    let (cfg, r) = check_config(None, f);
    assert!(cfg.is_none());
    assert_eq!(r.status, Status::Fail);
    assert!(r.hint.unwrap().contains("codehop-companion setup"));
    assert_eq!(check_config(Some("{not json"), f).1.status, Status::Fail);
    assert!(check_config(Some("[]"), f).0.is_none());
    assert_eq!(
        check_config(Some(r#"{"port":"80a"}"#), f).1.status,
        Status::Fail
    );
    assert_eq!(
        check_config(Some(r#"{"port":70000}"#), f).1.status,
        Status::Fail
    );
    let (cfg, r) = check_config(Some(r#"{"host":"127.0.0.1"}"#), f);
    assert_eq!(r.status, Status::Ok);
    let cfg = cfg.unwrap();
    assert_eq!(cfg.port(), Some(47823));
    assert_eq!(cfg.host(), "127.0.0.1");
    assert!(!cfg.gmail_enabled());
}

#[test]
fn check_tokens_presence_only() {
    let _g = english();
    let cfg = Config::from_user(&json!({ "tokens": { "extension": EXT, "phone": PHONE } }));
    let r = check_tokens(&cfg);
    assert_eq!(statuses(&r), [Status::Ok, Status::Ok]);
    assert!(!format!("{r:?}").contains(EXT) && !format!("{r:?}").contains(PHONE));
    let empty = Config::from_user(&json!({}));
    assert_eq!(
        statuses(&check_tokens(&empty)),
        [Status::Fail, Status::Warn]
    );
}

#[test]
fn netstat_parsing_and_binding() {
    let mut a = listening_addresses(NETSTAT_EN, 47823);
    a.sort();
    assert_eq!(a, ["0.0.0.0", "::"]);
    assert_eq!(listening_addresses(NETSTAT_DE, 47823), ["127.0.0.1"]);
    assert!(listening_addresses(NETSTAT_EN, 47824).is_empty());
    assert!(listening_addresses("", 47823).is_empty());
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    assert!(bind_matches(&s(&["0.0.0.0"]), "0.0.0.0"));
    assert!(bind_matches(&s(&["::"]), "0.0.0.0"));
    assert!(!bind_matches(&s(&["127.0.0.1"]), "0.0.0.0"));
    assert!(bind_matches(&s(&["127.0.0.1"]), "127.0.0.1"));
    assert!(!bind_matches(&s(&["0.0.0.0"]), "127.0.0.1"));
    assert!(bind_matches(&s(&["::1"]), "localhost"));
    assert_eq!(probe_host("0.0.0.0"), "127.0.0.1");
    assert_eq!(probe_host("::"), "127.0.0.1");
    assert_eq!(probe_host("192.168.1.20"), "192.168.1.20");
}

#[tokio::test]
async fn healthy_setup_is_all_ok_and_prints_no_secret() {
    let _g = english();
    let p = healthy();
    let results = run_checks(&p).await;
    let report = format_report(&results);
    assert_eq!(
        statuses(&results),
        vec![Status::Ok; results.len()],
        "{report}"
    );
    assert_eq!(results.len(), 12);
    for secret in [EXT, PHONE, APP_PASSWORD, "refresh-secret-xyz", CLIENT_ID] {
        assert!(!report.contains(secret), "{secret}");
    }
    assert!(has(&report, "Extension token present"));
    assert!(has(&report, "0.0.0.0:47823"));
    assert_eq!(summarize(&results).exit_code, 0);
    assert_eq!(p.calls_imap.load(Ordering::SeqCst), 1);
    assert_eq!(p.calls_tls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn companion_not_running_is_a_failure() {
    let _g = english();
    let results = run_checks(&Fake {
        health: false,
        netstat: String::new(),
        ..healthy()
    })
    .await;
    let port = results
        .iter()
        .find(|r| r.text.contains("not running on port 47823"))
        .unwrap();
    assert_eq!(port.status, Status::Fail);
    assert!(port.hint.as_ref().unwrap().contains("codehop-companion"));
    assert_eq!(summarize(&results).exit_code, 1);
}

#[tokio::test]
async fn port_taken_or_bound_differently() {
    let _g = english();
    let foreign = run_checks(&Fake {
        health: false,
        ..healthy()
    })
    .await;
    assert!(
        foreign
            .iter()
            .any(|r| r.status == Status::Fail && r.text.contains("used by another program"))
    );
    let mismatch = run_checks(&Fake {
        netstat: NETSTAT_DE.into(),
        ..healthy()
    })
    .await;
    assert!(mismatch.iter().any(|r| {
        r.status == Status::Warn
            && r.text
                .contains("listens on 127.0.0.1, but the configuration says 0.0.0.0")
    }));
}

#[tokio::test]
async fn legacy_task_and_firewall_rule_are_warnings() {
    let _g = english();
    let results = run_checks(&Fake {
        tasks: vec!["Code Autofill"],
        rules: vec![("Code Autofill", (1, 1))],
        ..healthy()
    })
    .await;
    let text = format_report(&results);
    assert!(has(&text, "WARN  No autostart task \"Codehop\""), "{text}");
    assert!(has(
        &text,
        "WARN  Old autostart task \"Code Autofill\" is still registered"
    ));
    assert!(has(
        &text,
        "WARN  Firewall rule still has the old name \"Code Autofill\""
    ));
    assert_eq!(summarize(&results).exit_code, 0);
}

#[tokio::test]
async fn missing_firewall_rule_shows_the_command_loopback_needs_none() {
    let _g = english();
    let missing = run_checks(&Fake {
        rules: vec![],
        ..healthy()
    })
    .await;
    let fw = missing
        .iter()
        .find(|r| r.text.contains("No firewall rule"))
        .unwrap();
    assert_eq!(fw.status, Status::Warn);
    let hint = fw.hint.as_ref().unwrap();
    assert!(hint.contains("New-NetFirewallRule -DisplayName \"Codehop companion\""));
    assert!(hint.contains("-LocalPort 47823 -Profile Private"));

    let p = Fake {
        config: Some(
            json!({ "host": "127.0.0.1", "tokens": { "extension": EXT, "phone": PHONE } })
                .to_string(),
        ),
        netstat: NETSTAT_DE.into(),
        ..healthy()
    };
    let local = run_checks(&p).await;
    assert!(
        local
            .iter()
            .any(|r| r.status == Status::Ok && r.text.contains("not needed"))
    );
    assert_eq!(
        p.calls_firewall.load(Ordering::SeqCst),
        0,
        "firewall not queried for a loopback-only companion"
    );
    let unknown = run_checks(&Fake {
        rules_fail: true,
        ..healthy()
    })
    .await;
    assert!(
        unknown
            .iter()
            .any(|r| r.text == "Could not read the firewall rules")
    );
}

#[tokio::test]
async fn sources_enabled_but_incomplete_fail_disabled_are_skipped() {
    let _g = english();
    let broken = run_checks(&Fake {
        files: vec![],
        config: Some(
            json!({ "tokens": { "extension": EXT, "phone": PHONE }, "gmail": { "enabled": true, "user": "" }, "outlook": { "enabled": true, "clientId": "nope" } })
                .to_string(),
        ),
        ..healthy()
    })
    .await;
    let text = format_report(&broken);
    assert!(
        has(&text, "FAIL  Gmail is enabled, but no secrets are stored"),
        "{text}"
    );
    assert!(has(
        &text,
        "FAIL  Gmail is enabled, but the address or the app password is missing"
    ));
    assert!(has(
        &text,
        "FAIL  Outlook is enabled, but the application ID is missing or invalid"
    ));

    let signed_out = run_checks(&Fake {
        files: vec![(
            "secrets.bin",
            Ok(json!({ "gmailAppPassword": "x" }).to_string()),
        )],
        ..healthy()
    })
    .await;
    assert!(has(
        &format_report(&signed_out),
        "FAIL  Outlook: not signed in"
    ));

    let offline = format_report(
        &run_checks(&Fake {
            imap: false,
            tls: false,
            ..healthy()
        })
        .await,
    );
    assert!(has(&offline, "FAIL  Cannot reach imap.gmail.com:993"));
    assert!(has(&offline, "FAIL  Cannot reach graph.microsoft.com"));

    let p = Fake {
        config: Some(json!({ "tokens": { "extension": EXT, "phone": PHONE } }).to_string()),
        ..healthy()
    };
    let off = format_report(&run_checks(&p).await);
    assert!(has(&off, "OK    Gmail not set up"));
    assert!(has(&off, "OK    Outlook not set up"));
    assert_eq!(
        p.calls_imap.load(Ordering::SeqCst) + p.calls_tls.load(Ordering::SeqCst),
        0,
        "no network for sources that are not set up"
    );
}

#[tokio::test]
async fn secrets_that_dpapi_cannot_decrypt_are_a_failure() {
    let _g = english();
    let results = run_checks(&Fake {
        files: vec![("secrets.bin", Err(())), ("msal-cache.bin", Err(()))],
        ..healthy()
    })
    .await;
    assert!(
        results
            .iter()
            .any(|r| r.status == Status::Fail && r.text.contains("cannot be decrypted with DPAPI"))
    );
}

#[tokio::test]
async fn an_empty_secrets_file_decrypts_as_no_secrets() {
    let _g = english();
    let results = run_checks(&Fake {
        files: vec![("secrets.bin", Ok(String::new()))],
        config: Some(json!({ "tokens": { "extension": EXT, "phone": PHONE } }).to_string()),
        ..healthy()
    })
    .await;
    assert!(
        results
            .iter()
            .any(|r| r.status == Status::Ok && r.text == "Stored secrets decrypt with DPAPI")
    );
}

#[tokio::test]
async fn without_a_configuration_only_version_and_config_are_checked() {
    let _g = english();
    let results = run_checks(&Fake {
        config: None,
        ..healthy()
    })
    .await;
    assert_eq!(statuses(&results), [Status::Ok, Status::Fail]);
    assert_eq!(summarize(&results).exit_code, 1);
}

#[tokio::test]
async fn windows_only_checks_are_skipped_elsewhere() {
    let _g = english();
    let text = format_report(
        &run_checks(&Fake {
            windows: false,
            ..healthy()
        })
        .await,
    );
    assert!(has(&text, "WARN  DPAPI: skipped, Windows only"));
    assert!(has(&text, "WARN  Autostart task: skipped, Windows only"));
    assert!(has(&text, "WARN  Firewall rule: skipped, Windows only"));
}

#[test]
fn every_doctor_string_exists_in_english_and_german() {
    let src = include_str!("../doctor.rs");
    let mut keys: Vec<&str> = src
        .match_indices("\"doctor.")
        .map(|(i, _)| {
            let rest = &src[i + 1..];
            &rest[..rest.find('"').unwrap()]
        })
        .collect();
    keys.sort();
    keys.dedup();
    assert!(keys.len() > 40, "{}", keys.len());
    for k in keys {
        assert!(crate::i18n::raw(Lang::En, k).is_some(), "en: {k}");
        assert!(crate::i18n::raw(Lang::De, k).is_some(), "de: {k}");
    }
}

#[tokio::test]
async fn imap_greeting_ok_or_false_never_hangs() {
    async fn greet_with(reply: Option<&'static [u8]>) -> bool {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            if let Some(r) = reply {
                let _ = s.write_all(r).await;
            }
            let _ = s.shutdown().await;
        });
        let s = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(2), imap_greeting(s))
            .await
            .expect("never settled")
    }
    assert!(greet_with(Some(b"* OK Gimap ready\r\n")).await);
    assert!(!greet_with(Some(b"-ERR not imap\r\n")).await);
    assert!(!greet_with(None).await);
}

#[tokio::test]
async fn health_reads_the_companion_answer() {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        for body in ["{\"ok\":true}", "{\"ok\":false}"] {
            let (mut s, _) = l.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = s.read(&mut buf).await;
            let _ = s
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                )
                .await;
        }
    });
    assert!(health("127.0.0.1", port).await);
    assert!(!health("127.0.0.1", port).await);
}

#[tokio::test]
async fn update_line_reports_the_updater_state() {
    let _g = english();
    let line = |state: Option<serde_json::Value>, config: Option<serde_json::Value>| {
        let mut p = healthy();
        p.update_state = state.map(|s| s.to_string());
        if let Some(c) = config {
            p.config = Some(c.to_string());
        }
        let cfg = check_config(p.config.as_deref(), "config.json").0.unwrap();
        check_update(&cfg, &p)
    };
    let never = line(None, None);
    assert_eq!(never.status, Status::Ok);
    assert!(has(&never.text, "no check yet"), "{}", never.text);

    let current = line(
        Some(json!({ "lastCheck": 1_800_000_000_000i64, "latest": "2.0.0-dev" })),
        None,
    );
    assert_eq!(current.status, Status::Ok);
    assert!(has(&current.text, "2.0.0-dev"), "{}", current.text);

    let pending = line(
        Some(json!({ "lastCheck": 1_800_000_000_000i64, "latest": "2.0.1" })),
        None,
    );
    assert_eq!(pending.status, Status::Ok);
    assert!(has(&pending.text, "2.0.1"), "{}", pending.text);
    assert!(has(&pending.text, "no code is waiting"), "{}", pending.text);

    let failed = line(
        Some(json!({ "lastCheck": 1_800_000_000_000i64, "error": "network error: timed out" })),
        None,
    );
    assert_eq!(failed.status, Status::Warn);
    assert!(
        has(&failed.text, "network error: timed out"),
        "{}",
        failed.text
    );
    assert!(failed.hint.unwrap().contains("codehop-companion update"));

    let rolled = line(Some(json!({ "rolledBack": "2.0.1", "error": "x" })), None);
    assert_eq!(rolled.status, Status::Warn);
    assert!(has(&rolled.text, "2.0.1"), "{}", rolled.text);

    let off = line(
        Some(json!({ "lastCheck": 1 })),
        Some(
            json!({ "port": 47823, "tokens": { "extension": EXT, "phone": PHONE }, "autoUpdate": false }),
        ),
    );
    assert_eq!(off.status, Status::Ok);
    assert!(has(&off.text, "off"), "{}", off.text);

    let mut linux = healthy();
    linux.windows = false;
    let cfg = check_config(linux.config.as_deref(), "config.json")
        .0
        .unwrap();
    assert_eq!(check_update(&cfg, &linux).status, Status::Warn);
}
