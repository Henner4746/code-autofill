//! The HTTP and WebSocket API on port 47823 (docs/api.md), as companion/src/server.js.

pub mod http;
pub mod ratelimit;
mod ws;

use std::io;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Map, Value, json};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpListener;
use tokio::sync::{broadcast, watch};

use self::http::{Body, BodyError, Conn, Head, HeadError, Response};
use self::ratelimit::{Hit, RateLimiter};
use crate::ingest::{self, Message};
use crate::log::Log;
use crate::store::{Clock, CodeStore, Item, StoreEvent};
use crate::util::safe_equal;

pub const BODY_LIMIT: usize = 64 * 1024;
/// SMS bodies are small: even a 10-part SMS with emoji stays far below 4 KB.
pub const SMS_BODY_LIMIT: usize = 4 * 1024;
/// Each token may post this many SMS per minute; more answer 429 rate_limited.
pub const SMS_RATE_LIMIT: usize = 30;
pub const SMS_RATE_WINDOW_MS: i64 = 60_000;
/// WebSocket messages larger than this close the connection with 1009.
pub const WS_MAX_MESSAGE: usize = 16 * 1024;
/// Long polls are answered after this long without news.
pub const WAIT_MS: u64 = 45_000;

/// Which client a token belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Client {
    Extension,
    Phone,
}

impl Client {
    pub fn as_str(self) -> &'static str {
        match self {
            Client::Extension => "extension",
            Client::Phone => "phone",
        }
    }
}

/// Every API error is `{ error: <stable snake_case code>, message: <English text> }`. The messages are part of the
/// API, not of the console output, and are deliberately not localized.
pub const ERRORS: &[(&str, u16, &str)] = &[
    ("missing_text", 400, "The SMS has no message text."),
    ("unauthorized", 401, "Missing or wrong token."),
    (
        "invalid_signature",
        401,
        "The X-Signature header is missing or does not match the request body.",
    ),
    (
        "origin_not_allowed",
        403,
        "Requests from this Origin are not allowed.",
    ),
    (
        "phone_only",
        403,
        "Only the phone token may use this endpoint.",
    ),
    (
        "extension_only",
        403,
        "Only the extension token may use this endpoint.",
    ),
    ("not_found", 404, "Unknown path or method."),
    ("code_not_found", 404, "No unexpired code has this id."),
    (
        "too_large",
        413,
        "The request body is too large (SMS: 4 KB, other requests: 64 KB).",
    ),
    (
        "rate_limited",
        429,
        "Too many SMS for this token: at most 30 per minute.",
    ),
    ("internal", 500, "Internal error."),
];

fn fail(error: &str) -> Response {
    let (code, status, message) = ERRORS
        .iter()
        .find(|(c, _, _)| *c == error)
        .copied()
        .unwrap_or(("internal", 500, "Internal error."));
    Response::json(status, &json!({ "error": code, "message": message }))
}

/// Options of one server instance.
#[derive(Clone)]
pub struct ServerOptions {
    pub host: String,
    pub port: u16,
    pub extension_token: String,
    pub phone_token: String,
    pub sms_hmac_secret: Option<String>,
    /// Clock of the SMS rate limiter (tests replace it).
    pub now: Clock,
}

pub type NudgeFn = Arc<dyn Fn(Client, &str) + Send + Sync>;
pub type StatusFn = Arc<dyn Fn() -> Value + Send + Sync>;
/// Runs an update request (`POST /api/update`) and returns the JSON answer.
pub type UpdateFn = Arc<
    dyn Fn() -> std::pin::Pin<Box<dyn std::future::Future<Output = Value> + Send>> + Send + Sync,
>;

/// What the server works with besides its options.
#[derive(Clone)]
pub struct ServerDeps {
    pub store: Arc<CodeStore>,
    pub on_nudge: NudgeFn,
    pub status: StatusFn,
    /// The updater, for `POST /api/update`; `None` answers that path with 404 `not_found`.
    pub on_update: Option<UpdateFn>,
    pub log: Log,
}

pub(crate) struct Ctx {
    opts: ServerOptions,
    deps: ServerDeps,
    limiter: Mutex<RateLimiter>,
    shutdown: watch::Receiver<bool>,
}

/// A running server.
pub struct Server {
    addr: SocketAddr,
    shutdown: watch::Sender<bool>,
    task: tokio::task::JoinHandle<()>,
}

impl Server {
    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// Stops accepting, ends every connection and waits for the accept loop to finish.
    pub async fn stop(self) {
        let _ = self.shutdown.send(true);
        self.task.abort();
        let _ = self.task.await;
    }
}

/// Binds the configured address. An address in use comes back as [`io::ErrorKind::AddrInUse`].
pub async fn bind(host: &str, port: u16) -> io::Result<TcpListener> {
    let mut last = None;
    for addr in tokio::net::lookup_host((host, port)).await? {
        match TcpListener::bind(addr).await {
            Ok(l) => return Ok(l),
            Err(e) => last = Some(e),
        }
    }
    Err(last
        .unwrap_or_else(|| io::Error::new(io::ErrorKind::AddrNotAvailable, "no address to bind")))
}

/// Binds and starts the server; logs the listening line.
pub async fn start(opts: ServerOptions, deps: ServerDeps) -> io::Result<Server> {
    let listener = bind(&opts.host, opts.port).await?;
    Ok(serve(listener, opts, deps))
}

/// Serves on an already bound listener.
pub fn serve(listener: TcpListener, opts: ServerOptions, deps: ServerDeps) -> Server {
    let addr = listener
        .local_addr()
        .expect("bound listener has an address");
    deps.log.info(crate::t!(
        "server.listening",
        host = opts.host,
        port = addr.port()
    ));
    let (tx, rx) = watch::channel(false);
    let limiter = RateLimiter::new(SMS_RATE_LIMIT, SMS_RATE_WINDOW_MS, opts.now.clone());
    let ctx = Arc::new(Ctx {
        opts,
        deps,
        limiter: Mutex::new(limiter),
        shutdown: rx,
    });
    let task = tokio::spawn(async move {
        loop {
            let (stream, peer) = match listener.accept().await {
                Ok(s) => s,
                Err(_) => {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    continue;
                }
            };
            let _ = stream.set_nodelay(true);
            let ctx = ctx.clone();
            let mut shutdown = ctx.shutdown.clone();
            tokio::spawn(async move {
                tokio::select! {
                    _ = connection(Conn::new(stream, peer), ctx) => {}
                    _ = stopped(&mut shutdown) => {}
                }
            });
        }
    });
    Server {
        addr,
        shutdown: tx,
        task,
    }
}

/// Resolves once the server is stopping (the watch guard is not held across awaits).
pub(crate) async fn stopped(rx: &mut watch::Receiver<bool>) {
    let _ = rx.wait_for(|v| *v).await;
}

/// One client connection: requests one after another (keep-alive), or a WebSocket.
async fn connection<S: AsyncRead + AsyncWrite + Unpin + Send + 'static>(
    mut conn: Conn<S>,
    ctx: Arc<Ctx>,
) {
    let mut first = true;
    loop {
        let idle = if first {
            Duration::from_secs(60)
        } else {
            Duration::from_secs(5)
        };
        first = false;
        let head = match conn.read_head(idle, Duration::from_secs(60)).await {
            Ok(h) => h,
            Err(HeadError::TooLarge) => {
                let _ = conn
                    .write_all(b"HTTP/1.1 431 Request Header Fields Too Large\r\nConnection: close\r\n\r\n")
                    .await;
                return;
            }
            Err(HeadError::Bad) => {
                let _ = conn
                    .write_all(b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n")
                    .await;
                return;
            }
            Err(HeadError::Closed | HeadError::Io(_)) => return,
        };
        if head.is_upgrade() {
            ws::upgrade(conn, head, ctx).await;
            return;
        }
        let mut body = Body::new(head.framing);
        let response = match handle(&mut conn, &head, &mut body, &ctx).await {
            Ok(Some(r)) => r,
            // The client went away during a long poll, or the body was far too large: close without an answer
            Ok(None) => return,
            Err(e) => {
                ctx.deps
                    .log
                    .error(format!("{} {e}", crate::t!("server.error")));
                fail("internal")
            }
        };
        let keep_alive = head.keep_alive && !response.close;
        if conn.write_all(&response.bytes(keep_alive)).await.is_err() || !keep_alive {
            return;
        }
        // A body the handler did not read is thrown away, so the next request starts where it should
        if !body.is_done() && !body.discard(&mut conn, BODY_LIMIT).await {
            return;
        }
    }
}

/// The request URL, or None when the target does not parse (e.g. the absolute form "http://[").
fn request_url(target: &str) -> Option<url::Url> {
    let base = url::Url::parse("http://localhost").expect("valid base");
    url::Url::options().base_url(Some(&base)).parse(target).ok()
}

fn query(url: &url::Url, name: &str) -> Option<String> {
    url.query_pairs()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.into_owned())
}

fn is_loopback(peer: &SocketAddr) -> bool {
    match peer {
        SocketAddr::V4(a) => a.ip().octets() == [127, 0, 0, 1],
        SocketAddr::V6(a) => {
            let ip = a.ip();
            ip.is_loopback()
                || ip
                    .to_ipv4_mapped()
                    .is_some_and(|v4| v4.octets() == [127, 0, 0, 1])
        }
    }
}

/// Browsers always send Origin; the Android app and SMS forwarders send none. Anything that comes from a web page
/// other than the extension itself or a page on this PC is refused, even with a valid token.
pub fn origin_allowed(origin: Option<&str>) -> bool {
    let Some(origin) = origin else {
        return true;
    };
    let o = origin.to_lowercase();
    if o.starts_with("chrome-extension://") {
        return true;
    }
    let rest = if let Some(r) = o.strip_prefix("http://") {
        r
    } else if let Some(r) = o.strip_prefix("https://") {
        r
    } else {
        return false;
    };
    let after_host = ["localhost", "127.0.0.1", "[::1]"]
        .iter()
        .find_map(|h| rest.strip_prefix(h));
    match after_host {
        Some("") => true,
        Some(port) => port
            .strip_prefix(':')
            .is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())),
        None => false,
    }
}

/// The token a request carries: Bearer header, then X-Token, then ?token=.
fn request_token(head: &Head, url: &url::Url) -> Option<String> {
    let header = head.header("authorization").unwrap_or("");
    if let Some(t) = header.strip_prefix("Bearer ") {
        return Some(t.to_string());
    }
    match head.header("x-token") {
        Some(t) if !t.is_empty() => Some(t.to_string()),
        _ => query(url, "token"),
    }
}

/// Which client is this?
fn authenticate(
    head: &Head,
    url: &url::Url,
    peer: &SocketAddr,
    opts: &ServerOptions,
) -> Option<Client> {
    let token = request_token(head, url)?;
    // never let an empty token match an empty configured token
    if token.is_empty() {
        return None;
    }
    // The extension may connect only from this PC and only as a Chrome extension (no web page can fake that)
    if !opts.extension_token.is_empty()
        && safe_equal(token.as_bytes(), opts.extension_token.as_bytes())
    {
        let origin = head.header("origin").unwrap_or("");
        if !is_loopback(peer) {
            return None;
        }
        if !origin.is_empty() && !origin.starts_with("chrome-extension://") {
            return None;
        }
        return Some(Client::Extension);
    }
    if !opts.phone_token.is_empty() && safe_equal(token.as_bytes(), opts.phone_token.as_bytes()) {
        return Some(Client::Phone);
    }
    None
}

/// Optional HMAC signature (e.g. the "SMS to URL Forwarder" app: header X-Signature = hex(HMAC-SHA256(body))).
fn signature_ok(head: &Head, raw: &[u8], secret: Option<&str>) -> bool {
    let Some(secret) = secret else {
        return true;
    };
    let sig = head.header("x-signature").unwrap_or("").to_lowercase();
    let expected = crate::util::hmac_sha256_hex(secret.as_bytes(), raw);
    safe_equal(sig.as_bytes(), expected.as_bytes())
}

/// The parsed body: JSON, or form data (some SMS forwarding apps send that). None for JSON `null`, which the
/// Node.js companion could not read either (it answered 500).
fn parse_body(raw: &[u8]) -> Option<Value> {
    if raw.is_empty() {
        return Some(Value::Object(Map::new()));
    }
    let text = String::from_utf8_lossy(raw);
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Null) => None,
        Ok(v) => Some(v),
        Err(_) => {
            let mut m = Map::new();
            for (k, v) in form_urlencoded::parse(text.as_bytes()) {
                m.insert(k.into_owned(), Value::String(v.into_owned()));
            }
            Some(Value::Object(m))
        }
    }
}

fn js_truthy_field<'a>(body: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter()
        .filter_map(|k| body.get(*k))
        .find(|v| crate::config::truthy(Some(v)))
}

fn js_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".to_string(),
        Value::Array(a) => a.iter().map(js_string).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".to_string(),
    }
}

/// `Number(v)` of JavaScript for the values an SMS time can have. NaN when it is no number.
fn js_number(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                0.0
            } else {
                t.parse::<f64>()
                    .ok()
                    .filter(|f| f.is_finite())
                    .unwrap_or(f64::NAN)
            }
        }
        _ => f64::NAN,
    }
}

/// Accepts the fields of various SMS forwarding formats (our own app, "SMS to URL Forwarder", Tasker ...).
pub fn normalize_sms(body: &Value, now: i64) -> Message {
    let from = js_truthy_field(
        body,
        &[
            "from",
            "sender",
            "phoneNumber",
            "address",
            "number",
            "originatingAddress",
        ],
    )
    .map(js_string)
    .unwrap_or_default();
    let text = js_truthy_field(body, &["text", "message", "body", "msg", "content"])
        .map(js_string)
        .unwrap_or_default();
    let mut ts = match js_truthy_field(
        body,
        &[
            "receivedAt",
            "timestamp",
            "sentStamp",
            "receivedStamp",
            "date",
        ],
    ) {
        None => now as f64,
        Some(v) => {
            let n = js_number(v);
            if n != 0.0 && !n.is_nan() {
                n
            } else {
                match v {
                    Value::String(s) => crate::util::parse_date_ms(s)
                        .filter(|t| *t != 0)
                        .map(|t| t as f64)
                        .unwrap_or(now as f64),
                    _ => now as f64,
                }
            }
        }
    };
    if ts < 1e12 {
        ts *= 1000.0; // seconds -> milliseconds
    }
    let id = body
        .get("id")
        .filter(|v| crate::config::truthy(Some(v)))
        .map(js_string);
    Message {
        source: "sms",
        id,
        from,
        text,
        received_at: Some(ts as i64),
        ..Message::default()
    }
}

/// /api/codes/<id>/used -> id, or None for any other path
fn used_path_id(path: &str) -> Option<String> {
    let rest = path.strip_prefix("/api/codes/")?;
    let id = rest.strip_suffix("/used")?;
    if id.is_empty() || id.contains('/') {
        return None;
    }
    percent_encoding::percent_decode_str(id)
        .decode_utf8()
        .ok()
        .map(|s| s.into_owned())
}

fn ok_with_code(item: Option<&Item>) -> Response {
    Response::json(
        200,
        &json!({ "ok": true, "code": item.map(crate::store::public_json) }),
    )
}

fn codes_json(items: &[Item]) -> Value {
    Value::Array(items.iter().map(crate::store::public_json).collect())
}

async fn read_json<S: AsyncRead + AsyncWrite + Unpin>(
    conn: &mut Conn<S>,
    body: &mut Body,
) -> Result<Value, Response> {
    match body.read_limited(conn, BODY_LIMIT).await {
        Ok(raw) => parse_body(&raw).ok_or_else(|| fail("internal")),
        Err(e) => Err(too_large_or_reset(e)),
    }
}

/// 413 with `Connection: close`, or a response marked for a reset (status 0) when the body was far too large.
fn too_large_or_reset(e: BodyError) -> Response {
    match e {
        BodyError::TooLarge { reset: false } => {
            let mut r = fail("too_large");
            r.close = true;
            r
        }
        BodyError::TooLarge { reset: true } | BodyError::Io(_) => Response {
            status: 0,
            body: Vec::new(),
            headers: Vec::new(),
            close: true,
        },
    }
}

/// Handles one request. Ok(None): close the connection without an answer.
async fn handle<S: AsyncRead + AsyncWrite + Unpin>(
    conn: &mut Conn<S>,
    head: &Head,
    body: &mut Body,
    ctx: &Ctx,
) -> Result<Option<Response>, String> {
    let r = route(conn, head, body, ctx).await?;
    Ok(r.filter(|r| r.status != 0))
}

async fn route<S: AsyncRead + AsyncWrite + Unpin>(
    conn: &mut Conn<S>,
    head: &Head,
    body: &mut Body,
    ctx: &Ctx,
) -> Result<Option<Response>, String> {
    let Some(url) = request_url(&head.target) else {
        return Ok(Some(fail("not_found")));
    };
    let path = url.path().to_string();
    let method = head.method.as_str();
    if method == "GET" && path == "/health" {
        return Ok(Some(Response::json(
            200,
            &json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") }),
        )));
    }
    if !origin_allowed(head.header("origin")) {
        return Ok(Some(fail("origin_not_allowed")));
    }
    let Some(client) = authenticate(head, &url, &conn.peer, &ctx.opts) else {
        return Ok(Some(fail("unauthorized")));
    };
    if client == Client::Phone && path == "/api/status" {
        return Ok(Some(fail("extension_only")));
    }

    if method == "POST" && (path == "/api/sms" || path == "/sms") {
        if client != Client::Phone {
            return Ok(Some(fail("phone_only")));
        }
        let token = request_token(head, &url).unwrap_or_default();
        let hit = ctx.limiter.lock().unwrap().hit(&token);
        if let Hit::Limited(seconds) = hit {
            // The body is thrown away unread (after the answer)
            let mut r = fail("rate_limited");
            r.headers.push(("retry-after", seconds.to_string()));
            return Ok(Some(r));
        }
        let mut raw = match body.read_limited(conn, SMS_BODY_LIMIT).await {
            Ok(raw) => raw,
            Err(e) => return Ok(Some(too_large_or_reset(e))),
        };
        if !signature_ok(head, &raw, ctx.opts.sms_hmac_secret.as_deref()) {
            raw.fill(0);
            return Ok(Some(fail("invalid_signature")));
        }
        let parsed = parse_body(&raw);
        raw.fill(0);
        let Some(parsed) = parsed else {
            return Err("Cannot read the SMS body".to_string());
        };
        let mut sms = normalize_sms(&parsed, crate::util::now_ms());
        drop(parsed);
        if sms.text.is_empty() {
            return Ok(Some(fail("missing_text")));
        }
        // ingest() keeps only code, sender and service; the SMS text is dropped right here
        let item = ingest::ingest(&ctx.deps.store, &sms, &ctx.deps.log);
        sms.text.clear();
        return Ok(Some(ok_with_code(item.as_ref())));
    }

    if method == "GET" && path == "/api/codes" {
        return Ok(Some(Response::json(
            200,
            &json!({ "codes": codes_json(&ctx.deps.store.recent()) }),
        )));
    }

    if method == "GET" && path == "/api/wait" {
        return Ok(wait(conn, &url, ctx).await);
    }

    // Mark one code used. Idempotent; the first call broadcasts { type: 'used', id } to every client.
    if method == "POST" {
        if let Some(id) = used_path_id(&path) {
            return Ok(Some(match ctx.deps.store.mark_used(&id) {
                Some(item) => ok_with_code(Some(&item)),
                None => fail("code_not_found"),
            }));
        }
    }

    if method == "POST" && path == "/api/nudge" {
        let v = match read_json(conn, body).await {
            Ok(v) => v,
            Err(r) => return Ok(Some(r)),
        };
        let hostname = v
            .get("hostname")
            .filter(|h| crate::config::truthy(Some(h)))
            .map(js_string)
            .unwrap_or_default();
        (ctx.deps.on_nudge)(client, &hostname);
        return Ok(Some(Response::json(200, &json!({ "ok": true }))));
    }

    // Legacy form of POST /api/codes/:id/used, kept for older clients: always answers ok, also for unknown ids
    if method == "POST" && path == "/api/used" {
        let v = match read_json(conn, body).await {
            Ok(v) => v,
            Err(r) => return Ok(Some(r)),
        };
        let id = v
            .get("id")
            .filter(|i| crate::config::truthy(Some(i)))
            .map(js_string)
            .unwrap_or_default();
        ctx.deps.store.mark_used(&id);
        return Ok(Some(Response::json(200, &json!({ "ok": true }))));
    }

    if method == "GET" && path == "/api/status" {
        return Ok(Some(Response::json(200, &(ctx.deps.status)())));
    }

    // Check for an update now and install it (codehop-companion update). Only from this PC, with the extension
    // token; the answer comes once the check and the download are done.
    if method == "POST" && path == "/api/update" {
        if let Some(update) = &ctx.deps.on_update {
            if client != Client::Extension {
                return Ok(Some(fail("extension_only")));
            }
            return Ok(Some(Response::json(200, &update().await)));
        }
    }

    Ok(Some(fail("not_found")))
}

/// Long polling for the phone app: waits up to 45 s for a new code or a used event (no WebSocket needed).
async fn wait<S: AsyncRead + AsyncWrite + Unpin>(
    conn: &mut Conn<S>,
    url: &url::Url,
    ctx: &Ctx,
) -> Option<Response> {
    let num = |name: &str| -> Option<f64> {
        query(url, name).map(|s| {
            let n = js_number(&Value::String(s));
            if n.is_nan() { 0.0 } else { n }
        })
    };
    let since = num("since").unwrap_or(0.0);
    // `after` (newer clients): the `now` of the previous answer, compared with the time a code reached the store.
    // The older `since` compares the mail's or SMS's own time and is kept for clients that send it.
    let after = num("after");
    let store = &ctx.deps.store;
    let snapshot = || {
        // `now` is taken first, so nothing that happens after it can be skipped by the next request
        let now = crate::util::now_ms();
        let all = store.recent();
        let is_new = |c: &Item| match after {
            None => (c.received_at as f64) > since,
            Some(a) => (c.added_at as f64) >= a,
        };
        let used_new = |c: &Item| match (after, c.used_at) {
            (_, None) => false,
            (None, Some(u)) => (u as f64) > since,
            (Some(a), Some(u)) => (u as f64) >= a,
        };
        let codes: Vec<Value> = all
            .iter()
            .filter(|c| is_new(c) && !c.used)
            .map(crate::store::public_json)
            .collect();
        let events: Vec<Value> = all
            .iter()
            .filter(|c| c.used && used_new(c))
            .map(|c| json!({ "type": "used", "id": c.id }))
            .collect();
        (codes, events, now)
    };
    let respond = |(codes, events, now): (Vec<Value>, Vec<Value>, i64)| {
        Response::json(
            200,
            &json!({ "codes": codes, "events": events, "now": now }),
        )
    };
    // Subscribed before the first look, so nothing in between is missed
    let mut events = store.subscribe();
    let first = snapshot();
    if !first.0.is_empty() || !first.1.is_empty() {
        return Some(respond(first));
    }
    let deadline = tokio::time::Instant::now() + Duration::from_millis(WAIT_MS);
    let mut shutdown = ctx.shutdown.clone();
    loop {
        tokio::select! {
            ev = events.recv() => match ev {
                Ok(StoreEvent::Code(_) | StoreEvent::Used(_)) | Err(broadcast::error::RecvError::Lagged(_)) => {
                    // Lets events of the same moment (e.g. a code and a used event) come in one answer
                    tokio::task::yield_now().await;
                    return Some(respond(snapshot()));
                }
                Err(broadcast::error::RecvError::Closed) => return Some(respond(snapshot())),
            },
            _ = tokio::time::sleep_until(deadline) => return Some(respond(snapshot())),
            _ = stopped(&mut shutdown) => return None,
            r = conn.fill() => match r {
                // The client went away: nothing to answer
                Ok(0) | Err(_) => return None,
                Ok(_) => {}
            },
        }
    }
}

/// The status object for /api/status: `{ sources: [...], codes: n }`.
pub fn status_json(sources: Vec<Value>, codes: usize) -> Value {
    json!({ "sources": sources, "codes": codes })
}

pub(crate) fn hello_json(client: Client, store: &CodeStore) -> String {
    json!({ "type": "hello", "client": client.as_str(), "codes": codes_json(&store.recent()) })
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins() {
        assert!(origin_allowed(None));
        assert!(origin_allowed(Some("chrome-extension://abc")));
        assert!(origin_allowed(Some("http://localhost:5173")));
        assert!(origin_allowed(Some("http://LOCALHOST")));
        assert!(origin_allowed(Some("https://127.0.0.1:47823")));
        assert!(origin_allowed(Some("http://[::1]:1")));
        for o in [
            "",
            "null",
            "https://evil.example",
            "http://localhost.evil.example",
            "http://127.0.0.1.evil.example:47823",
            "http://localhost:",
            "http://localhost:80/x",
            "ftp://localhost",
        ] {
            assert!(!origin_allowed(Some(o)), "{o}");
        }
    }

    #[test]
    fn sms_fields() {
        let now = 1_800_000_000_000;
        let m = normalize_sms(
            &json!({ "sender": "Bank", "message": "Code 1234", "sentStamp": 1_764_795_600 }),
            now,
        );
        assert_eq!((m.from.as_str(), m.text.as_str()), ("Bank", "Code 1234"));
        assert_eq!(m.received_at, Some(1_764_795_600_000));
        let m = normalize_sms(
            &json!({ "from": 4917, "text": "x", "receivedAt": "1764795600000", "id": 7 }),
            now,
        );
        assert_eq!(m.from, "4917");
        assert_eq!(m.received_at, Some(1_764_795_600_000));
        assert_eq!(m.id.as_deref(), Some("7"));
        let m = normalize_sms(&json!({ "text": "x", "date": "2026-12-04T15:59:58Z" }), now);
        assert_eq!(m.received_at, Some(1_796_399_998_000));
        let m = normalize_sms(&json!({ "text": "x", "date": "garbage" }), now);
        assert_eq!(m.received_at, Some(now));
        let m = normalize_sms(
            &json!({ "from": "", "sender": "S", "text": "" , "body": "B"}),
            now,
        );
        assert_eq!((m.from.as_str(), m.text.as_str()), ("S", "B"));
    }

    #[test]
    fn used_paths() {
        assert_eq!(used_path_id("/api/codes/abc/used").as_deref(), Some("abc"));
        assert_eq!(
            used_path_id("/api/codes/a%20b/used").as_deref(),
            Some("a b")
        );
        assert_eq!(used_path_id("/api/codes/%E0%A4%A/used"), None);
        assert_eq!(used_path_id("/api/codes//used"), None);
        assert_eq!(used_path_id("/api/codes/a/b/used"), None);
        assert_eq!(used_path_id("/api/codes/a/used/x"), None);
    }

    #[test]
    fn bad_targets_do_not_parse() {
        assert!(request_url("http://[").is_none());
        assert_eq!(request_url("/api/../health").unwrap().path(), "/health");
        assert_eq!(
            query(&request_url("/api/codes?token=a%2Bb+c").unwrap(), "token").as_deref(),
            Some("a+b c")
        );
    }

    #[test]
    fn form_bodies() {
        let v = parse_body(b"from=Bank&text=Code+1234").unwrap();
        assert_eq!(v["text"], "Code 1234");
        assert_eq!(parse_body(b"null"), None);
        assert_eq!(parse_body(b"").unwrap(), json!({}));
    }
}
