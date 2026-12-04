//! A fake Microsoft Graph (and token endpoint) on 127.0.0.1, a Rust port of companion/bench/fake-graph.js:
//!
//!   GET /v1.0/me/mailFolders/{inbox|junkemail}/messages?$filter=receivedDateTime ge <iso>&$orderby=receivedDateTime
//!       desc&$top=n&$select=a,b,c
//!   GET /v1.0/me/messages/{id}?$select=a,b,c
//!   POST /consumers/oauth2/v2.0/token
//!
//! $select is honoured (only the named fields come back, plus id and @odata.etag, as Graph does). It counts
//! requests and response bytes, answers with 429 + Retry-After on demand, and holds requests until released (a
//! request whose client goes away while held is not counted).
#![allow(dead_code)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;

#[derive(Clone, Debug)]
pub struct Request {
    pub url: String,
    pub kind: String,
    pub status: u16,
    pub bytes: usize,
    pub prefer: Option<String>,
}

impl Request {
    fn param(&self, name: &str) -> Option<String> {
        let u = url::Url::parse(&format!("http://x{}", self.url)).ok()?;
        u.query_pairs()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.into_owned())
    }

    pub fn select(&self) -> Option<String> {
        self.param("$select")
    }

    pub fn filter(&self) -> Option<String> {
        self.param("$filter")
    }
}

pub struct Mail {
    pub folder: String,
    pub headers: Value,
    pub value: Value,
}

#[derive(Default)]
pub struct State {
    pub mails: Vec<Mail>,
    pub throttle: Vec<(u16, u64)>,
    pub throttle_at: Option<(usize, u16, u64)>,
    pub counter: usize,
    pub held: bool,
    pub requests: Vec<Request>,
    pub bytes_sent: usize,
    /// Answers of the token endpoint, in order; the form bodies it received.
    pub token_answers: Vec<(u16, Value)>,
    pub token_forms: Vec<String>,
}

#[derive(Clone)]
pub struct FakeGraph {
    pub state: Arc<Mutex<State>>,
    pub inflight: Arc<AtomicUsize>,
    release: Arc<Notify>,
    pub port: u16,
}

pub fn iso(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .unwrap()
        .format("%Y-%m-%dT%H:%M:%SZ")
        .to_string()
}

impl FakeGraph {
    pub async fn start() -> FakeGraph {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let g = FakeGraph {
            state: Arc::new(Mutex::new(State::default())),
            inflight: Arc::new(AtomicUsize::new(0)),
            release: Arc::new(Notify::new()),
            port,
        };
        let s = g.clone();
        tokio::spawn(async move {
            loop {
                let Ok((sock, _)) = listener.accept().await else {
                    continue;
                };
                let s = s.clone();
                tokio::spawn(async move { s.connection(sock).await });
            }
        });
        g
    }

    pub fn base(&self) -> String {
        format!("http://127.0.0.1:{}/v1.0", self.port)
    }

    pub fn authority(&self) -> String {
        format!("http://127.0.0.1:{}/consumers", self.port)
    }

    /// Adds a message. Body is plain text (outlook.body-content-type="text").
    #[allow(clippy::too_many_arguments)]
    pub fn add(
        &self,
        folder: &str,
        id: &str,
        from: &str,
        name: &str,
        subject: &str,
        body: &str,
        received: &str,
        headers: Value,
    ) {
        self.state.lock().unwrap().mails.push(Mail {
            folder: folder.into(),
            headers,
            value: json!({
                "id": id,
                "receivedDateTime": received,
                "subject": subject,
                "from": { "emailAddress": { "name": name, "address": from } },
                "body": { "contentType": "text", "content": body },
            }),
        });
    }

    pub fn throttle_next(&self, n: usize, status: u16, seconds: u64) {
        let mut s = self.state.lock().unwrap();
        for _ in 0..n {
            s.throttle.push((status, seconds));
        }
    }

    /// The n-th request from now (1-based) is answered with status and Retry-After: seconds.
    pub fn throttle_nth(&self, n: usize, status: u16, seconds: u64) {
        let mut s = self.state.lock().unwrap();
        s.counter = 0;
        s.throttle_at = Some((n, status, seconds));
    }

    pub fn hold(&self) {
        self.state.lock().unwrap().held = true;
    }

    pub fn release(&self) {
        self.state.lock().unwrap().held = false;
        self.release.notify_waiters();
    }

    pub fn reset_counters(&self) {
        let mut s = self.state.lock().unwrap();
        s.requests.clear();
        s.bytes_sent = 0;
    }

    pub fn requests(&self) -> Vec<Request> {
        self.state.lock().unwrap().requests.clone()
    }

    pub fn bytes_sent(&self) -> usize {
        self.state.lock().unwrap().bytes_sent
    }

    fn answer(&self, method: &str, target: &str, body: &str) -> (u16, String, Value, Option<u64>) {
        let u = url::Url::parse(&format!("http://x{target}")).unwrap();
        let q = |name: &str| {
            u.query_pairs()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.into_owned())
        };
        let mut s = self.state.lock().unwrap();
        if method == "POST" && u.path() == "/consumers/oauth2/v2.0/token" {
            s.token_forms.push(body.to_string());
            let a = if s.token_answers.is_empty() {
                (
                    400,
                    json!({ "error": "invalid_request", "error_description": "no answer set" }),
                )
            } else {
                s.token_answers.remove(0)
            };
            return (a.0, "token".into(), a.1, None);
        }
        s.counter += 1;
        let nth = s
            .throttle_at
            .filter(|(n, _, _)| *n == s.counter)
            .map(|(_, status, seconds)| (status, seconds));
        if nth.is_some() {
            s.throttle_at = None;
        }
        if let Some((status, seconds)) =
            nth.or_else(|| (!s.throttle.is_empty()).then(|| s.throttle.remove(0)))
        {
            return (
                status,
                "throttled".into(),
                json!({ "error": { "code": "ApplicationThrottled", "message": "Application is over its MailboxConcurrency limit." } }),
                Some(seconds),
            );
        }
        let select: Vec<String> = q("$select")
            .unwrap_or_default()
            .split(',')
            .filter(|x| !x.is_empty())
            .map(str::to_string)
            .collect();
        let project = |m: &Mail| {
            let id = m.value["id"].as_str().unwrap();
            let mut out = json!({ "@odata.etag": format!("W/\"CQAAABYAAAD{id}\""), "id": id });
            for f in &select {
                if f == "internetMessageHeaders" {
                    out[f] = m.headers.clone();
                } else if let Some(v) = m.value.get(f) {
                    out[f] = v.clone();
                }
            }
            out
        };
        let path = u.path().to_string();
        if let Some(folder) = path
            .strip_prefix("/v1.0/me/mailFolders/")
            .and_then(|p| p.strip_suffix("/messages"))
        {
            let mut rows: Vec<&Mail> = s.mails.iter().filter(|m| m.folder == folder).collect();
            if let Some(filter) = q("$filter") {
                let Some(ge) = filter.strip_prefix("receivedDateTime ge ") else {
                    return (
                        400,
                        "error".into(),
                        json!({ "error": { "code": "BadRequest" } }),
                        None,
                    );
                };
                let from = codehop_companion::util::parse_date_ms(ge).unwrap();
                rows.retain(|m| {
                    codehop_companion::util::parse_date_ms(
                        m.value["receivedDateTime"].as_str().unwrap(),
                    )
                    .unwrap()
                        >= from
                });
            }
            if q("$orderby").as_deref() == Some("receivedDateTime desc") {
                rows.sort_by_key(|m| {
                    std::cmp::Reverse(
                        codehop_companion::util::parse_date_ms(
                            m.value["receivedDateTime"].as_str().unwrap(),
                        )
                        .unwrap(),
                    )
                });
            }
            let top: usize = q("$top").and_then(|t| t.parse().ok()).unwrap_or(10);
            let value: Vec<Value> = rows.into_iter().take(top).map(project).collect();
            return (
                200,
                "list".into(),
                json!({ "@odata.context": "https://graph.microsoft.com/v1.0/$metadata#messages", "value": value }),
                None,
            );
        }
        if let Some(id) = path.strip_prefix("/v1.0/me/messages/") {
            let id = percent_encoding::percent_decode_str(id)
                .decode_utf8_lossy()
                .into_owned();
            let Some(m) = s.mails.iter().find(|m| m.value["id"] == id.as_str()) else {
                return (
                    404,
                    "error".into(),
                    json!({ "error": { "code": "ErrorItemNotFound" } }),
                    None,
                );
            };
            let kind = if select.iter().any(|x| x == "internetMessageHeaders") {
                "headers"
            } else {
                "message"
            };
            return (200, kind.into(), project(m), None);
        }
        (
            400,
            "error".into(),
            json!({ "error": { "code": "BadRequest", "message": format!("unexpected {path}") } }),
            None,
        )
    }

    async fn connection(&self, mut sock: TcpStream) {
        let mut buf: Vec<u8> = Vec::new();
        loop {
            // request head
            let head_end = loop {
                if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    break i + 4;
                }
                let mut tmp = [0u8; 8192];
                match sock.read(&mut tmp).await {
                    Ok(0) | Err(_) => return,
                    Ok(n) => buf.extend_from_slice(&tmp[..n]),
                }
            };
            let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
            let mut lines = head.split("\r\n");
            let first = lines.next().unwrap_or("");
            let mut parts = first.split(' ');
            let method = parts.next().unwrap_or("").to_string();
            let target = parts.next().unwrap_or("").to_string();
            let mut prefer = None;
            let mut len = 0usize;
            for l in lines {
                if let Some((k, v)) = l.split_once(':') {
                    match k.trim().to_ascii_lowercase().as_str() {
                        "prefer" => prefer = Some(v.trim().to_string()),
                        "content-length" => len = v.trim().parse().unwrap_or(0),
                        _ => {}
                    }
                }
            }
            buf.drain(..head_end);
            while buf.len() < len {
                let mut tmp = [0u8; 8192];
                match sock.read(&mut tmp).await {
                    Ok(0) | Err(_) => return,
                    Ok(n) => buf.extend_from_slice(&tmp[..n]),
                }
            }
            let body = String::from_utf8_lossy(&buf[..len]).to_string();
            buf.drain(..len);

            self.inflight.fetch_add(1, Ordering::SeqCst);
            // Held: wait for release, or for the client to go away (an aborted request is not answered or counted)
            loop {
                let release = self.release.notified();
                if !self.state.lock().unwrap().held {
                    break;
                }
                let mut probe = [0u8; 1];
                tokio::select! {
                    _ = release => {}
                    r = sock.read(&mut probe) => {
                        if matches!(r, Ok(0) | Err(_)) {
                            self.inflight.fetch_sub(1, Ordering::SeqCst);
                            return;
                        }
                        buf.push(probe[0]);
                    }
                }
            }
            let (status, kind, value, retry) = self.answer(&method, &target, &body);
            let text = value.to_string();
            {
                let mut s = self.state.lock().unwrap();
                s.requests.push(Request {
                    url: target.clone(),
                    kind,
                    status,
                    bytes: text.len(),
                    prefer,
                });
                s.bytes_sent += text.len();
            }
            let mut resp = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\n",
                text.len()
            );
            if let Some(r) = retry {
                resp.push_str(&format!("retry-after: {r}\r\n"));
            }
            resp.push_str("\r\n");
            resp.push_str(&text);
            let ok = sock.write_all(resp.as_bytes()).await.is_ok();
            self.inflight.fetch_sub(1, Ordering::SeqCst);
            if !ok {
                return;
            }
        }
    }
}
