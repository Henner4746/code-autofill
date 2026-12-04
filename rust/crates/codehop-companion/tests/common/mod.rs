//! Helpers shared by the integration tests: a server on an ephemeral port, a raw HTTP client and a WebSocket client.
#![allow(dead_code)]

pub mod fake_github;
pub mod fake_graph;
pub mod fake_imap;

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use codehop_companion::log::Log;
use codehop_companion::server::{self, Client, Server, ServerDeps, ServerOptions};
use codehop_companion::store::{CodeStore, NewCode};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

pub const EXT: &str = "ext-token-0123456789abcdef";
pub const PHONE: &str = "phone-token-0123456789abcdef";
pub const EXT_ORIGIN: &str = "chrome-extension://abcdefghijklmnopabcdefghijklmnop";

pub struct TestServer {
    pub port: u16,
    pub store: Arc<CodeStore>,
    pub server: Option<Server>,
    pub nudges: Arc<Mutex<Vec<(Client, String)>>>,
}

impl TestServer {
    pub async fn stop(mut self) {
        if let Some(s) = self.server.take() {
            s.stop().await;
        }
    }
}

pub struct Start {
    pub extension: String,
    pub phone: String,
    pub hmac: Option<String>,
    pub clock: Option<Arc<AtomicI64>>,
    pub log: Log,
    pub on_update: Option<server::UpdateFn>,
}

impl Default for Start {
    fn default() -> Self {
        Start {
            extension: EXT.into(),
            phone: PHONE.into(),
            hmac: None,
            clock: None,
            log: Log::quiet(),
            on_update: None,
        }
    }
}

pub async fn start(s: Start) -> TestServer {
    let store = Arc::new(CodeStore::default());
    let nudges = Arc::new(Mutex::new(Vec::new()));
    let n = nudges.clone();
    let now: codehop_companion::store::Clock = match s.clock {
        Some(c) => Arc::new(move || c.load(Ordering::SeqCst)),
        None => codehop_companion::store::system_clock(),
    };
    let opts = ServerOptions {
        host: "127.0.0.1".into(),
        port: 0,
        extension_token: s.extension,
        phone_token: s.phone,
        sms_hmac_secret: s.hmac,
        now,
    };
    let deps = ServerDeps {
        store: store.clone(),
        on_nudge: Arc::new(move |c, h| n.lock().unwrap().push((c, h.to_string()))),
        status: Arc::new(|| server::status_json(Vec::new(), 0)),
        on_update: s.on_update,
        log: s.log,
    };
    let server = server::start(opts, deps).await.unwrap();
    TestServer {
        port: server.local_addr().port(),
        store,
        server: Some(server),
        nudges,
    }
}

pub async fn default_server() -> TestServer {
    start(Start::default()).await
}

#[derive(Debug)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Value,
}

impl Reply {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// Sends one request with `Connection: close` and reads the whole answer.
pub async fn request(
    port: u16,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
) -> Reply {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req =
        format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n");
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    if let Some(b) = body {
        req.push_str(&format!("Content-Length: {}\r\n", b.len()));
    }
    req.push_str("\r\n");
    let mut bytes = req.into_bytes();
    if let Some(b) = body {
        bytes.extend_from_slice(b);
    }
    s.write_all(&bytes).await.unwrap();
    let mut out = Vec::new();
    s.read_to_end(&mut out).await.unwrap();
    parse_reply(&out)
}

pub fn parse_reply(out: &[u8]) -> Reply {
    let text = String::from_utf8_lossy(out);
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let mut lines = head.split("\r\n");
    let status: u16 = lines
        .next()
        .unwrap()
        .split(' ')
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let headers = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect();
    let body = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(body).unwrap_or(Value::String(body.to_string()))
    };
    Reply {
        status,
        headers,
        body,
    }
}

pub async fn get(port: u16, path: &str, headers: &[(&str, &str)]) -> Reply {
    request(port, "GET", path, headers, None).await
}

pub async fn post_json(port: u16, path: &str, headers: &[(&str, &str)], body: &str) -> Reply {
    let mut h = vec![("Content-Type", "application/json")];
    h.extend_from_slice(headers);
    request(port, "POST", path, &h, Some(body.as_bytes())).await
}

pub fn bearer(t: &str) -> (&'static str, String) {
    ("Authorization", format!("Bearer {t}"))
}

/// Sends raw bytes and returns the status line of the answer ('' if the connection closes without one).
pub async fn raw_status_line(port: u16, text: &str) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    s.write_all(text.as_bytes()).await.unwrap();
    let mut out = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(1), s.read_to_end(&mut out)).await;
    String::from_utf8_lossy(&out)
        .split("\r\n")
        .next()
        .unwrap_or("")
        .to_string()
}

pub fn entry(code: &str, dedupe: &str) -> NewCode {
    NewCode {
        code: code.into(),
        source: codehop_core::Source::Sms,
        from: "Microsoft".into(),
        service_id: None,
        service_name: None,
        domains: vec!["live.com".into()],
        auto_submit: false,
        finance: false,
        confidence: 1.0,
        received_at: None,
        dedupe_key: Some(dedupe.into()),
    }
}

type WsStream = tokio_tungstenite::WebSocketStream<TcpStream>;

/// A WebSocket client that records every message.
pub struct WsClient {
    pub ws: WsStream,
    pub messages: Vec<Value>,
}

pub enum WsOutcome {
    Open(Box<WsClient>),
    Status(u16),
    Error,
}

pub async fn ws_connect(port: u16, token: &str, origin: Option<&str>) -> WsOutcome {
    let url = format!(
        "ws://127.0.0.1:{port}/ws?token={}",
        percent_encoding::utf8_percent_encode(token, percent_encoding::NON_ALPHANUMERIC)
    );
    let mut req = url.into_client_request().unwrap();
    if let Some(o) = origin {
        req.headers_mut().insert("Origin", o.parse().unwrap());
    }
    let stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    match tokio_tungstenite::client_async(req, stream).await {
        Ok((ws, _)) => {
            let mut c = WsClient {
                ws,
                messages: Vec::new(),
            };
            let hello = c.next(|m| m["type"] == "hello").await;
            assert_eq!(hello["type"], "hello");
            WsOutcome::Open(Box::new(c))
        }
        Err(tokio_tungstenite::tungstenite::Error::Http(r)) => {
            WsOutcome::Status(r.status().as_u16())
        }
        Err(_) => WsOutcome::Error,
    }
}

pub async fn ws_open(port: u16, token: &str, origin: Option<&str>) -> WsClient {
    match ws_connect(port, token, origin).await {
        WsOutcome::Open(c) => *c,
        _ => panic!("websocket refused"),
    }
}

impl WsClient {
    /// The first recorded or arriving message that `accepts`; panics after 3 s.
    pub async fn next(&mut self, accepts: impl Fn(&Value) -> bool) -> Value {
        if let Some(m) = self.messages.iter().find(|m| accepts(m)) {
            return m.clone();
        }
        let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
        loop {
            let msg = tokio::time::timeout_at(deadline, self.ws.next())
                .await
                .expect("websocket message timeout");
            match msg {
                Some(Ok(Message::Text(t))) => {
                    let v: Value = serde_json::from_str(t.as_str()).unwrap();
                    self.messages.push(v.clone());
                    if accepts(&v) {
                        return v;
                    }
                }
                Some(Ok(_)) => {}
                other => panic!("websocket ended: {other:?}"),
            }
        }
    }

    /// Reads what arrives within `ms` milliseconds.
    pub async fn drain(&mut self, ms: u64) {
        let deadline = tokio::time::Instant::now() + Duration::from_millis(ms);
        while let Ok(Some(Ok(m))) = tokio::time::timeout_at(deadline, self.ws.next()).await {
            if let Message::Text(t) = m {
                self.messages
                    .push(serde_json::from_str(t.as_str()).unwrap());
            }
        }
    }

    pub async fn send(&mut self, v: Value) {
        self.ws.send(Message::text(v.to_string())).await.unwrap();
    }

    pub fn count(&self, ty: &str) -> usize {
        self.messages.iter().filter(|m| m["type"] == ty).count()
    }
}

pub fn used_event(id: &str) -> Value {
    json!({ "type": "used", "id": id })
}

pub async fn delay(ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await;
}
