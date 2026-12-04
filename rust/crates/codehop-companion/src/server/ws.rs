//! WebSocket `/ws`: new codes and used events in real time to the extension and the phone.

use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::broadcast;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, Role, WebSocketConfig};
use tokio_tungstenite::tungstenite::{Error as WsError, Message, error::CapacityError};

use super::http::{Conn, Head, Prefixed};
use super::{Client, Ctx, WS_MAX_MESSAGE, authenticate, origin_allowed, request_url, stopped};
use crate::store::{Item, StoreEvent};

/// The server pings every client this often and drops one that did not answer the previous ping.
const PING_EVERY: Duration = Duration::from_secs(20);

async fn refuse<S: AsyncRead + AsyncWrite + Unpin>(mut conn: Conn<S>, status: &str) {
    let _ = conn
        .write_all(format!("HTTP/1.1 {status}\r\n\r\n").as_bytes())
        .await;
}

/// The checks `ws` makes before it accepts a handshake: GET, a 16-byte Sec-WebSocket-Key, version 8 or 13.
fn handshake_key(head: &Head) -> Option<String> {
    if head.method != "GET" || !head.header("upgrade")?.eq_ignore_ascii_case("websocket") {
        return None;
    }
    let key = head.header("sec-websocket-key")?.trim().to_string();
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(&key)
        .ok()?;
    if decoded.len() != 16 {
        return None;
    }
    matches!(head.header("sec-websocket-version")?, "8" | "13").then_some(key)
}

pub(super) async fn upgrade<S: AsyncRead + AsyncWrite + Unpin + Send + 'static>(
    mut conn: Conn<S>,
    head: Head,
    ctx: Arc<Ctx>,
) {
    if !origin_allowed(head.header("origin")) {
        return refuse(conn, "403 Forbidden").await;
    }
    let url = request_url(&head.target);
    let client = url
        .as_ref()
        .filter(|u| u.path() == "/ws")
        .and_then(|u| authenticate(&head, u, &conn.peer, &ctx.opts));
    let Some(client) = client else {
        return refuse(conn, "401 Unauthorized").await;
    };
    let Some(key) = handshake_key(&head) else {
        return refuse(conn, "400 Bad Request\r\nConnection: close").await;
    };
    let accept = tokio_tungstenite::tungstenite::handshake::derive_accept_key(key.as_bytes());
    let answer = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    if conn.write_all(answer.as_bytes()).await.is_err() {
        return;
    }
    let config = WebSocketConfig::default()
        .max_message_size(Some(WS_MAX_MESSAGE))
        .max_frame_size(Some(WS_MAX_MESSAGE));
    let stream = Prefixed::new(std::mem::take(&mut conn.buf), conn.stream);
    let ws = WebSocketStream::from_raw_socket(stream, Role::Server, Some(config)).await;
    session(ws, client, ctx).await;
}

async fn session<S: AsyncRead + AsyncWrite + Unpin>(
    ws: WebSocketStream<S>,
    client: Client,
    ctx: Arc<Ctx>,
) {
    let log = &ctx.deps.log;
    let store = &ctx.deps.store;
    let (mut sink, mut stream) = ws.split();
    let mut events = store.subscribe();
    if sink
        .send(Message::text(super::hello_json(client, store)))
        .await
        .is_err()
    {
        return;
    }
    log.info(crate::t!("server.wsConnected", client = client.as_str()));
    let mut ping = tokio::time::interval_at(tokio::time::Instant::now() + PING_EVERY, PING_EVERY);
    let mut alive = true;
    let mut shutdown = ctx.shutdown.clone();
    loop {
        tokio::select! {
            msg = stream.next() => match msg {
                Some(Ok(Message::Text(text))) => {
                    if let Some(reply) = on_message(text.as_str(), client, &ctx) {
                        let _ = sink.send(Message::text(reply)).await;
                    }
                }
                Some(Ok(Message::Binary(data))) => {
                    if let Some(reply) = on_message(&String::from_utf8_lossy(&data), client, &ctx) {
                        let _ = sink.send(Message::text(reply)).await;
                    }
                }
                Some(Ok(Message::Pong(_))) => alive = true,
                Some(Ok(Message::Ping(_) | Message::Frame(_))) => {
                    let _ = sink.flush().await;
                }
                Some(Ok(Message::Close(_))) | None => break,
                Some(Err(e)) => {
                    // A message over the limit closes this connection with 1009; only the message is logged,
                    // never the payload
                    if matches!(e, WsError::Capacity(CapacityError::MessageTooLong { .. })) {
                        let _ = sink
                            .send(Message::Close(Some(CloseFrame {
                                code: CloseCode::Size,
                                reason: "Max payload size exceeded".into(),
                            })))
                            .await;
                        log.warn(crate::t!(
                            "server.wsError",
                            client = client.as_str(),
                            message = "Max payload size exceeded"
                        ));
                    } else if !matches!(e, WsError::ConnectionClosed | WsError::AlreadyClosed) {
                        log.warn(crate::t!("server.wsError", client = client.as_str(), message = e));
                    }
                    break;
                }
            },
            ev = events.recv() => {
                let payload = match ev {
                    Ok(StoreEvent::Code(item)) => json!({ "type": "code", "code": Item::public_json(&item) }),
                    Ok(StoreEvent::Used(item)) => json!({ "type": "used", "id": item.id }),
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                };
                if sink.send(Message::text(payload.to_string())).await.is_err() {
                    break;
                }
            },
            _ = ping.tick() => {
                // Cleans up dead connections; the regular traffic also keeps the extension's service worker awake
                if !alive {
                    break;
                }
                alive = false;
                if sink.send(Message::Ping(Vec::new().into())).await.is_err() {
                    break;
                }
            },
            _ = stopped(&mut shutdown) => break,
        }
    }
    log.info(crate::t!("server.wsDisconnected", client = client.as_str()));
}

/// Handles one client message; returns a reply to send.
fn on_message(text: &str, client: Client, ctx: &Ctx) -> Option<String> {
    let msg: Value = serde_json::from_str(text).ok()?;
    let field = |name: &str| {
        msg.get(name)
            .filter(|v| crate::config::truthy(Some(v)))
            .map(super::js_string)
            .unwrap_or_default()
    };
    match msg.get("type").and_then(Value::as_str) {
        Some("nudge") => {
            (ctx.deps.on_nudge)(client, &field("hostname"));
            None
        }
        Some("used") => {
            ctx.deps.store.mark_used(&field("id"));
            None
        }
        Some("ping") => Some(json!({ "type": "pong" }).to_string()),
        _ => None,
    }
}
