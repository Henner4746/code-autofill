//! The sync engine's loops against a local fake of Gmail, Microsoft Graph and the PC companion, with a fake app
//! (`Host`) that records every callback.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use codehop_android::codes::{CodeBook, UsedCode};
use codehop_android::engine::{
    Engine, EngineHost, MailStatus, PcStatus, Shared, Timing, TokenError,
};
use codehop_android::mailclients::Endpoints;
use codehop_android::{Caution, Code, MailProvider, PcAddress, PcError, Trust};
use codehop_core::schedule::PollConfig;
use serde_json::{Value, json};

// ---------------------------------------------------------------------------------------------- Fake server

#[derive(Clone, Debug)]
struct Request {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: String,
}

impl Request {
    fn auth(&self) -> &str {
        self.headers.get("authorization").map_or("", String::as_str)
    }
}

type Handler = dyn Fn(&Request) -> (u16, String) + Send + Sync;

/// A tiny HTTP/1.1 server on 127.0.0.1: one request per connection (`Connection: close`), every request recorded.
struct Server {
    base: String,
    requests: Arc<Mutex<Vec<Request>>>,
}

impl Server {
    fn start(handler: impl Fn(&Request) -> (u16, String) + Send + Sync + 'static) -> Server {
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
                    let mut parts = line.split_whitespace();
                    let method = parts.next().unwrap_or("").to_string();
                    let path = parts.next().unwrap_or("").to_string();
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
                    let len: usize = headers
                        .get("content-length")
                        .and_then(|l| l.parse().ok())
                        .unwrap_or(0);
                    let mut body = vec![0; len];
                    reader.read_exact(&mut body).unwrap();
                    let req = Request {
                        method,
                        path,
                        headers,
                        body: String::from_utf8_lossy(&body).into_owned(),
                    };
                    log.lock().unwrap().push(req.clone());
                    let (status, body) = handler(&req);
                    let _ = write!(
                        stream,
                        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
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

// ---------------------------------------------------------------------------------------------- Fake app

#[derive(Clone, Debug, PartialEq)]
enum Event {
    Added(Code),
    Used(UsedCode),
    Reauth(MailProvider, i64),
    StatusChanged,
    Mail(MailStatus),
    Pc(PcStatus),
    PcSynced,
    PcFailed(PcError),
    Cursor(MailProvider, i64),
    HistoryId(String),
    Token(MailProvider, bool),
}

#[derive(Default)]
struct State {
    accounts: Vec<MailProvider>,
    generation: HashMap<MailProvider, i64>,
    /// Tokens handed out: the first is used until a forced refresh, then the second.
    tokens: (String, String),
    cursors: HashMap<MailProvider, i64>,
    history_id: String,
    pc: Option<PcAddress>,
    screen_on: bool,
    should_run: bool,
    events: Vec<Event>,
}

#[derive(Default)]
struct Host {
    s: Mutex<State>,
}

impl Host {
    fn new(f: impl FnOnce(&mut State)) -> Arc<Host> {
        let h = Host::default();
        {
            let mut s = h.s.lock().unwrap();
            s.tokens = ("t1".into(), "t2".into());
            s.screen_on = true;
            s.should_run = true;
            f(&mut s);
        }
        Arc::new(h)
    }

    fn push(&self, e: Event) {
        self.s.lock().unwrap().events.push(e);
    }

    fn events(&self) -> Vec<Event> {
        self.s.lock().unwrap().events.clone()
    }

    fn added(&self) -> Vec<Code> {
        self.events()
            .into_iter()
            .filter_map(|e| match e {
                Event::Added(c) => Some(c),
                _ => None,
            })
            .collect()
    }

    /// Waits up to 10 s for `f` to hold.
    fn until(&self, what: &str, f: impl Fn(&[Event]) -> bool) {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(10) {
            if f(&self.events()) {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("timed out waiting for {what}: {:#?}", self.events());
    }
}

/// The engine takes a `Box<dyn EngineHost>`; this one forwards to the shared fake.
struct Proxy(Arc<Host>);

impl EngineHost for Proxy {
    fn should_run(&self) -> bool {
        self.0.s.lock().unwrap().should_run
    }
    fn stop_self(&self) -> bool {
        true
    }
    fn active_accounts(&self) -> Vec<MailProvider> {
        self.0.s.lock().unwrap().accounts.clone()
    }
    fn generation(&self, provider: MailProvider) -> i64 {
        *self
            .0
            .s
            .lock()
            .unwrap()
            .generation
            .get(&provider)
            .unwrap_or(&1)
    }
    fn access_token(
        &self,
        provider: MailProvider,
        force_refresh: bool,
    ) -> Result<String, TokenError> {
        self.0.push(Event::Token(provider, force_refresh));
        let mut s = self.0.s.lock().unwrap();
        if force_refresh {
            s.tokens.0 = s.tokens.1.clone();
        }
        Ok(s.tokens.0.clone())
    }
    fn reauth_required(&self, provider: MailProvider, generation: i64) {
        self.0.push(Event::Reauth(provider, generation));
    }
    fn status_changed(&self) {
        self.0.push(Event::StatusChanged);
    }
    fn screen_on(&self) -> bool {
        self.0.s.lock().unwrap().screen_on
    }
    fn mail_cursor(&self, provider: MailProvider) -> i64 {
        *self
            .0
            .s
            .lock()
            .unwrap()
            .cursors
            .get(&provider)
            .unwrap_or(&0)
    }
    fn set_mail_cursor(&self, provider: MailProvider, value: i64) {
        self.0.s.lock().unwrap().cursors.insert(provider, value);
        self.0.push(Event::Cursor(provider, value));
    }
    fn gmail_history_id(&self) -> String {
        self.0.s.lock().unwrap().history_id.clone()
    }
    fn set_gmail_history_id(&self, value: String) {
        self.0.s.lock().unwrap().history_id = value.clone();
        self.0.push(Event::HistoryId(value));
    }
    fn pc_address(&self) -> Option<PcAddress> {
        self.0.s.lock().unwrap().pc.clone()
    }
    fn pc_synced(&self, _now: i64) {
        self.0.push(Event::PcSynced);
    }
    fn pc_failed(&self, error: PcError) {
        self.0.push(Event::PcFailed(error));
    }
    fn code_added(&self, code: Code) {
        self.0.push(Event::Added(code));
    }
    fn code_used(&self, used: UsedCode) {
        self.0.push(Event::Used(used));
    }
    fn mail_status(&self, status: MailStatus) {
        self.0.push(Event::Mail(status));
    }
    fn pc_status(&self, status: PcStatus) {
        self.0.push(Event::Pc(status));
    }
}

const FAST: Timing = Timing {
    poll: PollConfig {
        burst_interval_ms: 50,
        burst_window_ms: 60_000,
        idle_interval_ms: 100,
        recheck_ms: 100,
    },
    idle_wait_ms: 300,
    offline_wait_ms: 300,
    rate_limit_pause_ms: 60_000,
    backoff_start_ms: 50,
    backoff_max_ms: 200,
    pc_lookback_ms: 5 * 60_000,
};

struct Running {
    engine: Arc<Engine>,
    threads: Vec<thread::JoinHandle<()>>,
    shared: Arc<Shared>,
    codes: Arc<CodeBook>,
}

impl Running {
    fn start(host: &Arc<Host>, server: &str, mail: bool, pc: bool) -> Running {
        let shared = Arc::new(Shared::default());
        let codes = Arc::new(CodeBook::new());
        let endpoints = Endpoints {
            gmail: format!("{server}/gmail"),
            graph: format!("{server}/graph"),
        };
        let engine = Arc::new(Engine::with(
            Box::new(Proxy(host.clone())),
            codes.clone(),
            shared.clone(),
            endpoints,
            FAST,
        ));
        let mut threads = Vec::new();
        if mail {
            let e = engine.clone();
            threads.push(thread::spawn(move || e.run_mail_loop()));
        }
        if pc {
            let e = engine.clone();
            threads.push(thread::spawn(move || e.run_pc_loop()));
        }
        Running {
            engine,
            threads,
            shared,
            codes,
        }
    }

    fn stop(self) {
        self.engine.stop();
        for t in self.threads {
            t.join().unwrap();
        }
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

fn b64url(s: &str) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let b = s.as_bytes();
    let mut out = String::new();
    for chunk in b.chunks(3) {
        let n = (chunk[0] as u32) << 16
            | (*chunk.get(1).unwrap_or(&0) as u32) << 8
            | *chunk.get(2).unwrap_or(&0) as u32;
        for i in 0..=chunk.len() {
            out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

fn gmail_message(
    id: &str,
    from: &str,
    subject: &str,
    body: &str,
    dmarc: &str,
    labels: &[&str],
    at: i64,
) -> Value {
    json!({
        "id": id,
        "labelIds": labels,
        "internalDate": at.to_string(),
        "payload": {
            "mimeType": "text/plain",
            "headers": [
                {"name": "Authentication-Results", "value": format!("mx.google.com; dmarc={dmarc} header.from=github.com")},
                {"name": "From", "value": from},
                {"name": "Subject", "value": subject},
            ],
            "body": {"data": b64url(body)},
        }
    })
}

// ---------------------------------------------------------------------------------------------- Mail

#[test]
fn gmail_first_poll_searches_by_time_then_follows_the_history() {
    let t = now();
    let history_calls = Arc::new(AtomicUsize::new(0));
    let hc = history_calls.clone();
    let server = Server::start(move |r| {
        assert_eq!(r.auth(), "Bearer t1");
        let p = r.path.as_str();
        if p.starts_with("/gmail/profile") {
            (200, json!({"historyId": "100"}).to_string())
        } else if p.starts_with("/gmail/messages?") {
            assert!(
                p.contains("q=after%3A") && p.contains("includeSpamTrash=true"),
                "{p}"
            );
            (
                200,
                json!({"messages": [{"id": "m1"}, {"id": "sent"}]}).to_string(),
            )
        } else if p.starts_with("/gmail/history?") {
            let n = hc.fetch_add(1, Ordering::SeqCst);
            // The second history read continues from where the first one ended
            assert!(
                p.contains(if n == 0 {
                    "startHistoryId=100&"
                } else {
                    "startHistoryId=105&"
                }),
                "{p}"
            );
            if n == 0 {
                let added = json!([{"messagesAdded": [{"message": {"id": "m2"}}, {"message": {"id": "m1"}}]}]);
                (
                    200,
                    json!({"history": added, "historyId": "105"}).to_string(),
                )
            } else {
                (200, json!({"historyId": "105"}).to_string())
            }
        } else if p.starts_with("/gmail/messages/m1?format=full") {
            let m = gmail_message(
                "m1",
                "GitHub <noreply@github.com>",
                "Your launch code",
                "Code: 482913",
                "pass",
                &["INBOX"],
                t,
            );
            (200, m.to_string())
        } else if p.starts_with("/gmail/messages/m2?format=full") {
            let m = gmail_message(
                "m2",
                "\"Git Hub\" <noreply@github.com>",
                "Sign in",
                "Use 771234 to sign in",
                "fail",
                &["INBOX"],
                t,
            );
            (200, m.to_string())
        } else if p.starts_with("/gmail/messages/sent?format=full") {
            let m = gmail_message(
                "sent",
                "me <me@example.org>",
                "Code",
                "Code: 111999",
                "pass",
                &["SENT"],
                t,
            );
            (200, m.to_string())
        } else {
            (404, "{}".into())
        }
    });
    let host = Host::new(|s| s.accounts = vec![MailProvider::Google]);
    let run = Running::start(&host, &server.base, true, false);
    host.until("two codes", |_| host.added().len() >= 2);
    host.until("history caught up", |_| {
        history_calls.load(Ordering::SeqCst) >= 2
    });
    let codes = run.codes.clone();
    run.stop();

    let added = host.added();
    assert_eq!(added.len(), 2, "m1 once, the sent mail never");
    let a = &added[0];
    assert_eq!(
        (a.id.as_str(), a.code.as_str(), a.source.as_str()),
        ("gmail-m1", "482913", "gmail")
    );
    assert_eq!(a.trust, Trust::Trusted);
    assert_eq!(a.service.as_deref(), Some("GitHub"));
    assert!(a.offered_directly);
    let b = &added[1];
    assert_eq!((b.id.as_str(), b.code.as_str()), ("gmail-m2", "771234"));
    assert_eq!(b.trust, Trust::Unverified);
    assert_eq!(b.caution, Some(Caution::Unverified));
    assert_eq!(
        b.service.as_deref(),
        Some("Git Hub"),
        "the sender's own name, not the service"
    );
    assert_eq!(codes.recent(now()).len(), 2);

    let events = host.events();
    // The first poll stored the mailbox position taken before the search, the history then moved it on
    assert!(events.contains(&Event::HistoryId("100".into())));
    assert!(events.contains(&Event::HistoryId("105".into())));
    // New mail was read: the cursor was written at once
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Cursor(MailProvider::Google, _)))
    );
    assert!(events.contains(&Event::Mail(MailStatus::Ready {
        providers: vec![MailProvider::Google]
    })));
    // Every message was fetched once
    let paths = server.paths();
    assert_eq!(
        paths
            .iter()
            .filter(|p| p.starts_with("/gmail/messages/m1"))
            .count(),
        1
    );
    assert_eq!(
        paths
            .iter()
            .filter(|p| p.starts_with("/gmail/messages/sent"))
            .count(),
        1
    );
}

#[test]
fn an_expired_history_id_falls_back_to_the_search() {
    let server = Server::start(|r| {
        let p = r.path.as_str();
        if p.starts_with("/gmail/history?") {
            (404, json!({"error": {"code": 404}}).to_string())
        } else if p.starts_with("/gmail/profile") {
            (200, json!({"historyId": 900}).to_string())
        } else if p.starts_with("/gmail/messages?") {
            (200, "{}".into())
        } else {
            (500, "{}".into())
        }
    });
    let t = now();
    let host = Host::new(|s| {
        s.accounts = vec![MailProvider::Google];
        s.history_id = "5".into();
        s.cursors.insert(MailProvider::Google, t - 30_000);
    });
    let run = Running::start(&host, &server.base, true, false);
    host.until("new history id", |e| {
        e.contains(&Event::HistoryId("900".into()))
    });
    run.stop();
    let paths = server.paths();
    assert!(
        paths[0].starts_with("/gmail/history?startHistoryId=5"),
        "{paths:?}"
    );
    assert!(paths[1].starts_with("/gmail/profile"), "{paths:?}");
}

#[test]
fn a_401_refreshes_the_token_once_and_a_second_one_asks_for_a_new_sign_in() {
    let refreshed_ok = Arc::new(AtomicBool::new(true));
    let ok = refreshed_ok.clone();
    let server = Server::start(move |r| {
        if r.auth() == "Bearer t2" && ok.load(Ordering::SeqCst) {
            (200, json!({"value": []}).to_string())
        } else {
            (
                401,
                json!({"error": {"code": "InvalidAuthenticationToken"}}).to_string(),
            )
        }
    });
    let host = Host::new(|s| {
        s.accounts = vec![MailProvider::Microsoft];
        s.generation.insert(MailProvider::Microsoft, 7);
    });
    let run = Running::start(&host, &server.base, true, false);
    host.until("refresh and success", |e| {
        e.contains(&Event::Token(MailProvider::Microsoft, true))
            && e.contains(&Event::Mail(MailStatus::Ready {
                providers: vec![MailProvider::Microsoft],
            }))
    });
    // The refreshed token stops working as well: sign in again
    refreshed_ok.store(false, Ordering::SeqCst);
    host.s.lock().unwrap().tokens = ("t2".into(), "t3".into());
    host.until("reauth", |e| {
        e.contains(&Event::Reauth(MailProvider::Microsoft, 7))
    });
    run.stop();
    assert!(
        !host
            .events()
            .iter()
            .any(|e| matches!(e, Event::StatusChanged)),
        "a reauth is no failure"
    );
}

#[test]
fn outlook_reads_inbox_and_junk() {
    let t = now();
    let iso = |ms: i64| codehop_android::mailclients::iso_utc(ms);
    let server = Server::start(move |r| {
        let p = r.path.as_str();
        assert_eq!(
            r.headers.get("prefer").map(String::as_str),
            Some("outlook.body-content-type=\"text\"")
        );
        let folder_junk = p.starts_with("/graph/junkemail/messages?");
        assert!(
            p.contains("$filter=receivedDateTime+ge+") && p.contains("internetMessageHeaders"),
            "{p}"
        );
        let m = json!({
            "id": if folder_junk { "j1" } else { "i1" },
            "subject": "Microsoft account security code",
            "from": {"emailAddress": {"name": "Microsoft account team", "address": "account-security-noreply@accountprotection.microsoft.com"}},
            "receivedDateTime": iso(t),
            "body": {"contentType": "text", "content": if folder_junk { "Security code: 555666" } else { "Security code: 123987" }},
        });
        (200, json!({"value": [m]}).to_string())
    });
    let host = Host::new(|s| s.accounts = vec![MailProvider::Microsoft]);
    let run = Running::start(&host, &server.base, true, false);
    host.until("two codes", |_| host.added().len() >= 2);
    run.stop();
    let added = host.added();
    let inbox = added.iter().find(|c| c.id == "outlook-i1").unwrap();
    // Microsoft's own mail delivered inside Outlook.com without Authentication-Results counts as genuine
    assert_eq!(inbox.trust, Trust::Trusted);
    assert_eq!(inbox.code, "123987");
    let junk = added.iter().find(|c| c.id == "outlook-j1").unwrap();
    assert_eq!(junk.trust, Trust::Spam);
    assert_eq!(junk.caution, Some(Caution::Spam));
    assert!(!junk.offered_directly);
}

#[test]
fn results_of_an_account_signed_out_during_the_poll_are_dropped() {
    let host = Host::new(|s| s.accounts = vec![MailProvider::Microsoft]);
    let h = host.clone();
    let server = Server::start(move |_| {
        // Signed out and in again while the request runs: a new generation
        *h.s.lock()
            .unwrap()
            .generation
            .entry(MailProvider::Microsoft)
            .or_insert(1) += 1;
        let m = json!({"id": "x", "subject": "Code", "from": {"emailAddress": {"address": "a@github.com"}},
            "receivedDateTime": codehop_android::mailclients::iso_utc(now()),
            "body": {"contentType": "text", "content": "Code 246810"}});
        (200, json!({"value": [m]}).to_string())
    });
    let run = Running::start(&host, &server.base, true, false);
    host.until("a few polls", |e| {
        e.iter().filter(|e| matches!(e, Event::Mail(_))).count() >= 3
    });
    run.stop();
    assert!(host.added().is_empty());
    assert!(!host.events().iter().any(|e| matches!(e, Event::Cursor(..))));
}

#[test]
fn a_429_pauses_the_account_and_marks_it_failing() {
    let server = Server::start(|_| (429, json!({"error": "rate"}).to_string()));
    let host = Host::new(|s| s.accounts = vec![MailProvider::Microsoft]);
    let run = Running::start(&host, &server.base, true, false);
    host.until("failed status", |e| {
        e.contains(&Event::Mail(MailStatus::Failed)) && e.len() > 6
    });
    let shared = run.shared.clone();
    // Several rounds later the account was still asked only once
    thread::sleep(Duration::from_millis(300));
    run.stop();
    assert!(shared.failing(MailProvider::Microsoft));
    assert_eq!(
        server.requests().len(),
        1,
        "rate limited: left alone for a minute"
    );
    assert_eq!(
        host.events()
            .iter()
            .filter(|e| **e == Event::StatusChanged)
            .count(),
        1
    );
}

#[test]
fn screen_off_without_burst_never_polls_and_a_burst_does() {
    let server = Server::start(|_| (200, json!({"value": []}).to_string()));
    let host = Host::new(|s| {
        s.accounts = vec![MailProvider::Microsoft];
        s.screen_on = false;
    });
    let run = Running::start(&host, &server.base, true, false);
    thread::sleep(Duration::from_millis(400));
    assert!(server.requests().is_empty(), "screen off, no burst");
    run.shared.burst(now(), &FAST.poll);
    host.until("a poll", |e| {
        e.iter()
            .any(|e| matches!(e, Event::Mail(MailStatus::Ready { .. })))
    });
    run.stop();
    assert!(!server.requests().is_empty());
}

#[test]
fn offline_means_no_requests() {
    let server = Server::start(|_| (200, json!({"value": []}).to_string()));
    let host = Host::new(|s| {
        s.accounts = vec![MailProvider::Microsoft];
        s.pc = Some(PcAddress {
            url: "http://127.0.0.1:9".into(),
            token: "x".repeat(16),
        });
    });
    let run = Running::start(&host, &server.base, false, false);
    run.engine.set_online(false);
    let (e1, e2) = (run.engine.clone(), run.engine.clone());
    let a = thread::spawn(move || e1.run_mail_loop());
    let b = thread::spawn(move || e2.run_pc_loop());
    host.until("offline status", |e| {
        e.contains(&Event::Pc(PcStatus::Offline))
    });
    thread::sleep(Duration::from_millis(200));
    run.engine.stop();
    a.join().unwrap();
    b.join().unwrap();
    assert!(server.requests().is_empty());
}

#[test]
fn nothing_to_do_stops_the_service() {
    let host = Host::new(|s| s.should_run = false);
    let run = Running::start(&host, "http://127.0.0.1:9", true, false);
    let t = Instant::now();
    for t in run.threads {
        t.join().unwrap();
    }
    assert!(t.elapsed() < Duration::from_secs(2));
}

// ---------------------------------------------------------------------------------------------- PC

fn link(server: &Server) -> PcAddress {
    PcAddress {
        url: server.base.clone(),
        token: "0123456789abcdef".into(),
    }
}

#[test]
fn pc_long_poll_brings_codes_and_used_events() {
    let t = now();
    let waits = Arc::new(AtomicUsize::new(0));
    let w = waits.clone();
    let server = Server::start(move |r| {
        assert_eq!(r.auth(), "Bearer 0123456789abcdef");
        if r.path == "/api/codes" {
            return (200, json!({"codes": []}).to_string());
        }
        assert!(r.path.starts_with("/api/wait?since="), "{}", r.path);
        match w.fetch_add(1, Ordering::SeqCst) {
            0 => {
                let code = json!({"id": "pc-1", "code": "135790", "source": "sms", "from": "GitHub", "serviceId": "github",
                    "serviceName": "GitHub", "autoSubmit": true, "receivedAt": t, "expiresAt": t + 600_000});
                (
                    200,
                    json!({"codes": [code], "events": [], "now": t + 1}).to_string(),
                )
            }
            1 => {
                assert!(r.path.ends_with(&format!("&after={}", t + 1)), "{}", r.path);
                (200, json!({"codes": [], "events": [{"type": "used", "id": "pc-1"}, {"type": "other", "id": "x"}], "now": t + 2}).to_string())
            }
            _ => {
                thread::sleep(Duration::from_millis(100));
                (
                    200,
                    json!({"codes": [], "events": [], "now": t + 3}).to_string(),
                )
            }
        }
    });
    let host = Host::new(|s| s.pc = Some(link(&server)));
    let run = Running::start(&host, &server.base, false, true);
    host.until("used event", |e| {
        e.iter().any(|e| matches!(e, Event::Used(_)))
    });
    run.stop();
    let added = host.added();
    assert_eq!(added.len(), 1);
    assert_eq!(added[0].pc_id.as_deref(), Some("pc-1"));
    assert!(added[0].offered_directly);
    let used = host
        .events()
        .into_iter()
        .find_map(|e| match e {
            Event::Used(u) => Some(u),
            _ => None,
        })
        .unwrap();
    assert_eq!(used.code.id, "pc-1");
    assert!(used.code.used && !used.self_reported);
    let events = host.events();
    assert_eq!(
        events.iter().find(|e| matches!(e, Event::Pc(_))),
        Some(&Event::Pc(PcStatus::Connected))
    );
    assert!(events.contains(&Event::PcSynced));
    assert_eq!(server.paths()[0], "/api/codes");
}

#[test]
fn an_unreachable_pc_backs_off_and_reports_the_error() {
    let server = Server::start(|_| {
        (
            401,
            json!({"error": "unauthorized", "message": "x"}).to_string(),
        )
    });
    let host = Host::new(|s| s.pc = Some(link(&server)));
    let run = Running::start(&host, &server.base, false, true);
    host.until("three failures", |e| {
        e.iter().filter(|e| matches!(e, Event::PcFailed(_))).count() >= 3
    });
    run.stop();
    let events = host.events();
    assert!(events.contains(&Event::PcFailed(PcError::Http {
        status: 401,
        error: Some("unauthorized".into())
    })));
    assert!(events.contains(&Event::Pc(PcStatus::Unreachable)));
    assert!(!events.contains(&Event::PcSynced));
    // Back-off 50, 100, 200 ms: the connection check is never skipped while not connected
    assert!(server.paths().iter().all(|p| p == "/api/codes"));
}

#[test]
fn not_paired_waits_until_woken() {
    let host = Host::new(|_| {});
    let run = Running::start(&host, "http://127.0.0.1:9", false, true);
    host.until("not paired", |e| {
        e.contains(&Event::Pc(PcStatus::NotPaired))
    });
    let server = Server::start(|r| {
        if r.path == "/api/codes" {
            (200, json!({"codes": []}).to_string())
        } else {
            thread::sleep(Duration::from_millis(50));
            (200, json!({"codes": [], "now": 1}).to_string())
        }
    });
    host.s.lock().unwrap().pc = Some(link(&server));
    run.shared.wake_pc();
    host.until("connected", |e| e.contains(&Event::Pc(PcStatus::Connected)));
    run.stop();
}

#[test]
fn sms_forward_and_used_report_reach_the_pc() {
    let server = Server::start(|r| {
        if r.path == "/api/sms" {
            let body: Value = serde_json::from_str(&r.body).unwrap();
            assert_eq!(body["from"], "GitHub");
            assert_eq!(body["receivedStamp"], 42);
            assert_eq!(
                r.headers.get("content-type").map(String::as_str),
                Some("application/json; charset=utf-8")
            );
            (200, json!({"code": null}).to_string())
        } else if r.path == "/api/codes/a%2Fb/used" {
            assert_eq!(r.method, "POST");
            (200, json!({"ok": true}).to_string())
        } else {
            (404, json!({"error": "code_not_found"}).to_string())
        }
    });
    let l = link(&server);
    assert_eq!(
        codehop_android::pc::pc_forward_sms(
            l.clone(),
            "GitHub".into(),
            "Code 123456".into(),
            42,
            9_000
        ),
        Ok(())
    );
    assert_eq!(
        codehop_android::pc::pc_mark_used(l.clone(), "a/b".into()),
        Ok(true)
    );
    assert_eq!(
        codehop_android::pc::pc_mark_used(l, "gone".into()),
        Ok(false)
    );
}
