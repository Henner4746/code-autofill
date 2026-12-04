//! Port of companion/test/server.test.js and the server part of redaction.test.js.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use codehop_companion::log::{Log, redact_code};
use codehop_companion::server::{SMS_BODY_LIMIT, SMS_RATE_LIMIT, SMS_RATE_WINDOW_MS};
use common::*;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

fn h(pairs: &[(&'static str, String)]) -> Vec<(&'static str, String)> {
    pairs.to_vec()
}

fn refs<'a>(v: &'a [(&'static str, String)]) -> Vec<(&'static str, &'a str)> {
    v.iter().map(|(k, v)| (*k, v.as_str())).collect()
}

#[tokio::test]
async fn basics_auth_and_origins() {
    let srv = default_server().await;
    let p = srv.port;
    assert!(p > 0 && p != 47823, "listens on an ephemeral port");
    assert_eq!(
        get(p, "/health", &[]).await.status,
        200,
        "health needs no token"
    );
    assert_eq!(
        get(p, "/health", &[]).await.body,
        json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") })
    );
    assert_eq!(get(p, "/api/codes", &[]).await.status, 401, "missing token");

    // wrong token
    for t in ["nope", &format!("{EXT}x")] {
        let b = h(&[bearer(t)]);
        assert_eq!(get(p, "/api/codes", &refs(&b)).await.status, 401);
    }
    assert_eq!(get(p, "/api/codes?token=nope", &[]).await.status, 401);

    // extension token from loopback without Origin is accepted
    let b = h(&[bearer(EXT)]);
    let r = get(p, "/api/codes", &refs(&b)).await;
    assert_eq!(r.status, 200);
    assert_eq!(r.body, json!({ "codes": [] }));
    assert_eq!(
        r.header("content-type"),
        Some("application/json; charset=utf-8")
    );
    assert_eq!(r.header("cache-control"), Some("no-store"));

    // extension token with chrome-extension:// Origin is accepted
    let b = h(&[bearer(EXT), ("Origin", EXT_ORIGIN.into())]);
    assert_eq!(get(p, "/api/codes", &refs(&b)).await.status, 200);
    // phone token with a loopback Origin is accepted
    let b = h(&[bearer(PHONE), ("Origin", "http://localhost:5173".into())]);
    assert_eq!(get(p, "/api/codes", &refs(&b)).await.status, 200);
    // query and X-Token work too
    assert_eq!(
        get(p, &format!("/api/codes?token={PHONE}"), &[])
            .await
            .status,
        200
    );
    assert_eq!(
        get(p, "/api/codes", &[("X-Token", PHONE)]).await.status,
        200
    );

    // foreign Origin is rejected even with a valid token
    for origin in [
        "https://evil.example",
        "http://localhost.evil.example",
        "http://127.0.0.1.evil.example:47823",
        "null",
    ] {
        for token in [EXT, PHONE] {
            let b = h(&[bearer(token), ("Origin", origin.into())]);
            assert_eq!(
                get(p, "/api/codes", &refs(&b)).await.status,
                403,
                "{origin} was accepted"
            );
        }
    }
    // extension token from a web page on this PC is rejected
    let b = h(&[bearer(EXT), ("Origin", "http://localhost:8080".into())]);
    assert_eq!(get(p, "/api/codes", &refs(&b)).await.status, 401);
    srv.stop().await;
}

#[tokio::test]
async fn phone_token_posts_sms_extension_token_cannot() {
    let srv = default_server().await;
    let body = json!({ "from": "Microsoft", "text": "Ihr Microsoft-Sicherheitscode lautet 8312" })
        .to_string();
    let e = h(&[bearer(EXT)]);
    assert_eq!(
        post_json(srv.port, "/api/sms", &refs(&e), &body)
            .await
            .status,
        403
    );
    let ph = h(&[bearer(PHONE)]);
    let r = post_json(srv.port, "/api/sms", &refs(&ph), &body).await;
    assert_eq!(r.status, 200);
    assert_eq!(r.body["code"]["code"], "8312");
    srv.stop().await;
}

#[tokio::test]
async fn websocket_origin_and_token_rules() {
    let srv = default_server().await;
    let p = srv.port;
    assert!(matches!(
        ws_connect(p, EXT, Some("https://evil.example")).await,
        WsOutcome::Status(403)
    ));
    assert!(matches!(
        ws_connect(p, "nope", Some(EXT_ORIGIN)).await,
        WsOutcome::Status(401)
    ));
    let WsOutcome::Open(c) = ws_connect(p, EXT, Some(EXT_ORIGIN)).await else {
        panic!("extension refused");
    };
    assert_eq!(c.messages[0]["client"], "extension");
    let WsOutcome::Open(c) = ws_connect(p, PHONE, None).await else {
        panic!("phone refused");
    };
    assert_eq!(c.messages[0]["client"], "phone");
    // the extension token from a web page origin on this PC is refused
    assert!(matches!(
        ws_connect(p, EXT, Some("http://localhost:8080")).await,
        WsOutcome::Status(401)
    ));
    srv.stop().await;
}

#[tokio::test]
async fn websocket_ping_pong_and_nudge() {
    let srv = default_server().await;
    let mut c = ws_open(srv.port, EXT, Some(EXT_ORIGIN)).await;
    c.send(json!({ "type": "ping" })).await;
    assert_eq!(
        c.next(|m| m["type"] == "pong").await,
        json!({ "type": "pong" })
    );
    c.send(json!({ "type": "nudge", "hostname": "login.live.com" }))
        .await;
    c.send(json!("not an object")).await;
    c.ws.send_raw_text("{broken").await;
    c.send(json!({ "type": "ping" })).await;
    c.drain(200).await;
    assert_eq!(c.count("pong"), 2);
    assert_eq!(
        srv.nudges.lock().unwrap().clone(),
        vec![(
            codehop_companion::server::Client::Extension,
            "login.live.com".to_string()
        )]
    );
    srv.stop().await;
}

trait SendRaw {
    async fn send_raw_text(&mut self, t: &str);
}

impl SendRaw for tokio_tungstenite::WebSocketStream<TcpStream> {
    async fn send_raw_text(&mut self, t: &str) {
        use futures_util::SinkExt;
        self.send(tokio_tungstenite::tungstenite::Message::text(t))
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn an_empty_configured_token_never_matches_a_missing_token() {
    let srv = start(Start {
        extension: String::new(),
        phone: String::new(),
        ..Start::default()
    })
    .await;
    assert_eq!(get(srv.port, "/api/codes", &[]).await.status, 401);
    assert_eq!(
        get(srv.port, "/api/codes", &[("X-Token", "")]).await.status,
        401
    );
    assert_eq!(
        get(srv.port, "/api/codes", &[("Authorization", "Bearer ")])
            .await
            .status,
        401
    );
    assert_eq!(get(srv.port, "/api/codes?token=", &[]).await.status, 401);
    srv.stop().await;
}

type Case = (
    &'static str,
    &'static str,
    Vec<(&'static str, String)>,
    Option<&'static str>,
    u16,
    &'static str,
);

#[tokio::test]
async fn every_error_is_a_code_and_an_english_message() {
    let srv = start(Start {
        hmac: Some("hmac-secret-0123456789".into()),
        ..Start::default()
    })
    .await;
    let p = srv.port;
    let ph = bearer(PHONE);
    let ex = bearer(EXT);
    let json_ct = ("Content-Type", "application/json".to_string());
    let cases: Vec<Case> = vec![
        ("GET", "/api/codes", vec![], None, 401, "unauthorized"),
        (
            "GET",
            "/api/codes",
            vec![ph.clone(), ("Origin", "https://evil.example".into())],
            None,
            403,
            "origin_not_allowed",
        ),
        (
            "GET",
            "/api/status",
            vec![ph.clone()],
            None,
            403,
            "extension_only",
        ),
        (
            "POST",
            "/api/sms",
            vec![json_ct.clone(), ex.clone()],
            Some("{\"text\":\"Code 1234\"}"),
            403,
            "phone_only",
        ),
        (
            "POST",
            "/api/sms",
            vec![json_ct.clone(), ph.clone()],
            Some("{\"text\":\"Code 1234\"}"),
            401,
            "invalid_signature",
        ),
        (
            "POST",
            "/api/sms",
            vec![json_ct.clone(), ph.clone(), ("X-Signature", "ab".into())],
            Some("{\"text\":\"Code 1234\"}"),
            401,
            "invalid_signature",
        ),
        ("GET", "/api/nope", vec![ph.clone()], None, 404, "not_found"),
        (
            "DELETE",
            "/api/codes",
            vec![ph.clone()],
            None,
            404,
            "not_found",
        ),
        (
            "POST",
            "/api/codes/does-not-exist/used",
            vec![ph.clone()],
            None,
            404,
            "code_not_found",
        ),
    ];
    for (method, path, headers, body, status, error) in cases {
        let r = request(p, method, path, &refs(&headers), body.map(str::as_bytes)).await;
        assert_eq!(r.status, status, "{error}: status");
        assert_eq!(r.body["error"], error);
        let obj = r.body.as_object().unwrap();
        let mut keys: Vec<&String> = obj.keys().collect();
        keys.sort();
        assert_eq!(keys, ["error", "message"]);
        let msg = r.body["message"].as_str().unwrap();
        assert!(
            msg.bytes().all(|b| (0x20..0x7f).contains(&b)),
            "{error}: message is plain English ASCII"
        );
        assert!(
            error
                .split('_')
                .all(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_lowercase()))
        );
    }
    srv.stop().await;
}

#[tokio::test]
async fn a_signed_sms_without_text_is_missing_text() {
    let secret = "hmac-secret-0123456789";
    let srv = start(Start {
        hmac: Some(secret.into()),
        ..Start::default()
    })
    .await;
    let body = "{\"from\":\"Microsoft\"}";
    let sig = codehop_companion::util::hmac_sha256_hex(secret.as_bytes(), body.as_bytes());
    let headers = h(&[("X-Signature", sig.to_uppercase()), bearer(PHONE)]);
    let r = post_json(srv.port, "/api/sms", &refs(&headers), body).await;
    assert_eq!(r.status, 400);
    assert_eq!(
        r.body,
        json!({ "error": "missing_text", "message": "The SMS has no message text." })
    );
    // and a signed SMS with text goes through
    let body = "{\"from\":\"Microsoft\",\"text\":\"Code 482913\"}";
    let sig = codehop_companion::util::hmac_sha256_hex(secret.as_bytes(), body.as_bytes());
    let headers = h(&[("X-Signature", sig), bearer(PHONE)]);
    let r = post_json(srv.port, "/api/sms", &refs(&headers), body).await;
    assert_eq!(r.status, 200);
    assert_eq!(r.body["code"]["code"], "482913");
    srv.stop().await;
}

#[tokio::test]
async fn mark_used_needs_a_token_404s_unknown_ids_broadcasts_once() {
    let srv = default_server().await;
    let p = srv.port;
    let ph = h(&[bearer(PHONE)]);

    let item = srv.store.add(entry("482913", "auth")).unwrap();
    let r = request(
        p,
        "POST",
        &format!("/api/codes/{}/used", item.id),
        &[],
        None,
    )
    .await;
    assert_eq!(r.status, 401);
    assert_eq!(r.body["error"], "unauthorized");
    assert!(!srv.store.recent()[0].used);

    for id in ["nope", "00000000-0000-4000-8000-000000000000", "%E0%A4%A"] {
        let r = request(
            p,
            "POST",
            &format!("/api/codes/{id}/used"),
            &refs(&ph),
            None,
        )
        .await;
        assert_eq!(r.status, 404, "{id}");
    }

    let mut ext = ws_open(p, EXT, Some(EXT_ORIGIN)).await;
    let mut phone = ws_open(p, PHONE, None).await;
    let item = srv.store.add(entry("482913", "idem")).unwrap();
    let id = item.id.clone();
    ext.next(|m| m["type"] == "code" && m["code"]["id"] == id.as_str())
        .await;

    let e = h(&[bearer(EXT)]);
    let first = request(p, "POST", &format!("/api/codes/{id}/used"), &refs(&e), None).await;
    assert_eq!(first.status, 200);
    assert_eq!(first.body["ok"], true);
    assert_eq!(first.body["code"]["id"], id.as_str());
    assert_eq!(first.body["code"]["used"], true);
    assert_eq!(ext.next(|m| m["type"] == "used").await, used_event(&id));
    assert_eq!(phone.next(|m| m["type"] == "used").await, used_event(&id));

    let again = request(
        p,
        "POST",
        &format!("/api/codes/{id}/used"),
        &refs(&ph),
        None,
    )
    .await;
    assert_eq!(again.status, 200);
    assert_eq!(again.body["code"]["used"], true);
    ext.drain(100).await;
    phone.drain(50).await;
    assert_eq!(ext.count("used"), 1, "no second broadcast");
    assert_eq!(phone.count("used"), 1, "no second broadcast");

    // GET /api/codes and the hello message include used
    let r = get(p, "/api/codes", &refs(&ph)).await;
    let codes = r.body["codes"].as_array().unwrap();
    assert!(codes.len() >= 2);
    assert!(codes.iter().all(|c| c["used"].is_boolean()));
    assert!(codes.iter().any(|c| c["used"] == true));
    assert!(codes.iter().any(|c| c["used"] == false));
    let ws = ws_open(p, PHONE, None).await;
    assert!(
        ws.messages[0]["codes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["used"].is_boolean())
    );
    srv.stop().await;
}

async fn wait(p: u16, q: &str) -> Value {
    let ph = h(&[bearer(PHONE)]);
    let r = get(p, &format!("/api/wait?{q}"), &refs(&ph)).await;
    assert_eq!(r.status, 200);
    r.body
}

fn ids(v: &Value) -> Vec<String> {
    v["codes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn long_poll_delivers_used_events() {
    let srv = default_server().await;
    let p = srv.port;
    let item = srv.store.add(entry("482913", "lp")).unwrap();
    let r1 = wait(p, "since=0").await;
    assert_eq!(ids(&r1), std::slice::from_ref(&item.id));
    assert_eq!(r1["events"], json!([]));
    let now1 = r1["now"].as_i64().unwrap();

    // A pending poll is answered as soon as another device marks the code used
    let pending = tokio::spawn(async move { wait(p, &format!("since={now1}")).await });
    delay(100).await;
    srv.store.mark_used(&item.id);
    let r2 = pending.await.unwrap();
    assert_eq!(r2["codes"], json!([]));
    assert_eq!(r2["events"], json!([used_event(&item.id)]));

    // An event that happened before the poll is delivered immediately, and only once
    let r3 = wait(p, &format!("since={now1}")).await;
    assert_eq!(r3["events"], json!([used_event(&item.id)]));
    let now2 = r2["now"].as_i64().unwrap();
    let pending2 = tokio::spawn(async move { wait(p, &format!("since={now2}")).await });
    delay(100).await;
    let next = srv.store.add(entry("777888", "lp2")).unwrap();
    let r4 = pending2.await.unwrap();
    assert_eq!(r4["events"], json!([]));
    assert_eq!(ids(&r4), [next.id]);
    srv.stop().await;
}

#[tokio::test]
async fn long_poll_with_after_delivers_a_late_code() {
    let srv = default_server().await;
    let p = srv.port;
    let first = srv.store.add(entry("246802", "first")).unwrap();
    let r1 = wait(p, "since=0&after=0").await;
    assert_eq!(ids(&r1), [first.id]);
    let now1 = r1["now"].as_i64().unwrap();

    // The mail arrived 3 s before the previous answer but reached the companion only now
    let q = format!("since={now1}&after={}", now1 + 1);
    let pending = tokio::spawn(async move { wait(p, &q).await });
    delay(100).await;
    let mut late = entry("482913", "late");
    late.received_at = Some(now1 - 3000);
    let late = srv.store.add(late).unwrap();
    let r2 = pending.await.unwrap();
    assert_eq!(ids(&r2), [late.id]);
    let now2 = r2["now"].as_i64().unwrap();

    // Not sent again once the client moves `after` on
    let q = format!("after={}", now2 + 1);
    let next = tokio::spawn(async move { wait(p, &q).await });
    // Without `after` the old comparison on the code's own time stays (older apps)
    let q = format!("since={now1}");
    let legacy = tokio::spawn(async move { wait(p, &q).await });
    delay(300).await;
    assert!(!next.is_finished());
    assert!(!legacy.is_finished());

    // A new code answers both waiting polls
    let fresh = srv.store.add(entry("135790", "fresh")).unwrap();
    assert_eq!(ids(&next.await.unwrap()), std::slice::from_ref(&fresh.id));
    assert_eq!(ids(&legacy.await.unwrap()), [fresh.id]);
    srv.stop().await;
}

#[tokio::test]
async fn old_clients_that_know_nothing_about_used_keep_working() {
    let srv = default_server().await;
    let p = srv.port;
    let mut legacy = ws_open(p, EXT, Some(EXT_ORIGIN)).await;

    let a = srv.store.add(entry("111222", "old-a")).unwrap();
    let r = wait(p, "since=0").await;
    assert_eq!(r["codes"][0]["code"], "111222");
    let since = r["now"].as_i64().unwrap();

    // Another device marks it used: the legacy poll just gets an empty list and polls again
    let pending = tokio::spawn(async move { wait(p, &format!("since={since}")).await });
    delay(100).await;
    let ph = h(&[bearer(PHONE)]);
    let r = request(
        p,
        "POST",
        &format!("/api/codes/{}/used", a.id),
        &refs(&ph),
        None,
    )
    .await;
    assert_eq!(r.status, 200);
    let r = pending.await.unwrap();
    assert_eq!(r["codes"], json!([]));
    let since = r["now"].as_i64().unwrap();

    let pending2 = tokio::spawn(async move { wait(p, &format!("since={since}")).await });
    delay(100).await;
    srv.store.add(entry("333444", "old-b")).unwrap();
    assert_eq!(pending2.await.unwrap()["codes"][0]["code"], "333444");
    legacy
        .next(|m| m["type"] == "code" && m["code"]["code"] == "333444")
        .await;
    let codes: Vec<&Value> = legacy
        .messages
        .iter()
        .filter(|m| m["type"] == "code")
        .map(|m| &m["code"]["code"])
        .collect();
    assert_eq!(codes, vec![&json!("111222"), &json!("333444")]);

    // The legacy endpoint and the legacy WebSocket message still work
    let r = request(
        p,
        "POST",
        "/api/used",
        &refs(&ph),
        Some(b"{\"id\":\"unknown\"}"),
    )
    .await;
    assert_eq!(r.body, json!({ "ok": true }));
    let c = srv.store.add(entry("555666", "old-c")).unwrap();
    legacy.send(used_event(&c.id)).await;
    assert_eq!(
        legacy
            .next(|m| m["type"] == "used" && m["id"] == c.id.as_str())
            .await,
        used_event(&c.id)
    );
    assert!(srv.store.recent().iter().any(|i| i.id == c.id && i.used));
    srv.stop().await;
}

/// A JSON SMS body of exactly `bytes` bytes (padded inside the text).
fn sms_of_size(bytes: usize, text: &str) -> String {
    let base = json!({ "from": "Microsoft", "text": text }).to_string();
    let pad = "x".repeat(bytes - base.len());
    json!({ "from": "Microsoft", "text": format!("{text}{pad}") }).to_string()
}

#[tokio::test]
async fn sms_relay_only_the_paired_phone_token_may_post() {
    let srv = default_server().await;
    let p = srv.port;
    let body = json!({ "from": "Microsoft", "text": "Code 8312" }).to_string();
    assert_eq!(
        post_json(p, "/api/sms", &[], &body).await.body["error"],
        "unauthorized"
    );
    let w = h(&[bearer("phone-token-wrong")]);
    assert_eq!(
        post_json(p, "/api/sms", &refs(&w), &body).await.body["error"],
        "unauthorized"
    );
    let x = format!("{PHONE}x");
    assert_eq!(
        post_json(p, "/api/sms", &[("X-Token", &x)], &body)
            .await
            .status,
        401
    );
    let e = h(&[bearer(EXT)]);
    assert_eq!(
        post_json(p, "/api/sms", &refs(&e), &body).await.body["error"],
        "phone_only"
    );
    assert_eq!(srv.store.recent().len(), 0);
    let ph = h(&[bearer(PHONE)]);
    assert_eq!(
        post_json(p, "/api/sms", &refs(&ph), &body).await.status,
        200
    );
    // the legacy /sms alias has the same rules
    assert_eq!(post_json(p, "/sms", &[], &body).await.status, 401);
    // form data is accepted as well
    let r = request(
        p,
        "POST",
        "/sms",
        &[
            ("Authorization", &format!("Bearer {PHONE}")),
            ("Content-Type", "application/x-www-form-urlencoded"),
        ],
        Some(b"sender=Bank&message=Code+771122"),
    )
    .await;
    assert_eq!(r.body["code"]["code"], "771122");
    assert_eq!(r.body["code"]["from"], "Bank");
    srv.stop().await;
}

/// Sends a chunked body in 1000-byte chunks.
async fn chunked_post(p: u16, path: &str, headers: &[(&str, &str)], payload: &[u8]) -> Reply {
    let mut s = TcpStream::connect(("127.0.0.1", p)).await.unwrap();
    let mut req = format!(
        "POST {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\nTransfer-Encoding: chunked\r\n"
    );
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    for chunk in payload.chunks(1000) {
        let mut c = format!("{:x}\r\n", chunk.len()).into_bytes();
        c.extend_from_slice(chunk);
        c.extend_from_slice(b"\r\n");
        if s.write_all(&c).await.is_err() {
            break;
        }
    }
    let _ = s.write_all(b"0\r\n\r\n").await;
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out).await;
    parse_reply(&out)
}

#[tokio::test]
async fn sms_relay_bodies_over_4k_are_413_and_nothing_is_stored() {
    let srv = default_server().await;
    let p = srv.port;
    assert_eq!(SMS_BODY_LIMIT, 4096);
    let ph = h(&[bearer(PHONE)]);

    let ok = post_json(
        p,
        "/api/sms",
        &refs(&ph),
        &sms_of_size(4096, "Ihr Microsoft-Sicherheitscode lautet 8312 "),
    )
    .await;
    assert_eq!(ok.status, 200);
    assert_eq!(ok.body["code"]["code"], "8312");

    let big = post_json(p, "/api/sms", &refs(&ph), &sms_of_size(4097, "Code 5544 ")).await;
    assert_eq!(big.status, 413);
    assert_eq!(
        big.body,
        json!({ "error": "too_large", "message": "The request body is too large (SMS: 4 KB, other requests: 64 KB)." })
    );
    assert_eq!(big.header("connection"), Some("close"));

    // Without Content-Length (chunked), the limit is enforced while reading
    let headers = [
        ("Content-Type", "application/json"),
        ("Authorization", &*format!("Bearer {PHONE}")),
    ];
    let chunked = chunked_post(
        p,
        "/api/sms",
        &headers,
        sms_of_size(6000, "Code 6655 ").as_bytes(),
    )
    .await;
    assert_eq!(chunked.status, 413);
    assert_eq!(chunked.body["error"], "too_large");
    // A small chunked body is read whole
    let small = chunked_post(
        p,
        "/api/sms",
        &headers,
        b"{\"from\":\"X\",\"text\":\"Code 909192\"}",
    )
    .await;
    assert_eq!(small.body["code"]["code"], "909192");

    let codes: Vec<String> = srv.store.recent().iter().map(|c| c.code.clone()).collect();
    assert_eq!(codes.len(), 2);
    assert!(codes.contains(&"8312".to_string()) && codes.contains(&"909192".to_string()));
    // other endpoints keep the 64 KB limit
    let nudge = post_json(
        p,
        "/api/nudge",
        &refs(&ph),
        &json!({ "hostname": "x".repeat(8000) }).to_string(),
    )
    .await;
    assert_eq!(nudge.status, 200);
    let huge = post_json(
        p,
        "/api/nudge",
        &refs(&ph),
        &json!({ "hostname": "x".repeat(70_000) }).to_string(),
    )
    .await;
    assert_eq!(huge.status, 413);
    srv.stop().await;
}

#[tokio::test]
async fn a_body_far_over_the_limit_is_cut_off() {
    let srv = default_server().await;
    let mut s = TcpStream::connect(("127.0.0.1", srv.port)).await.unwrap();
    let head = format!(
        "POST /api/sms HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {PHONE}\r\nContent-Length: 10000000\r\n\r\n"
    );
    s.write_all(head.as_bytes()).await.unwrap();
    let chunk = vec![b'x'; 64 * 1024];
    let mut sent = 0;
    while sent < 10_000_000 {
        if s.write_all(&chunk).await.is_err() {
            break;
        }
        sent += chunk.len();
    }
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out).await;
    assert!(
        sent < 10_000_000 || out.is_empty(),
        "the connection was not cut"
    );
    assert_eq!(get(srv.port, "/health", &[]).await.status, 200);
    srv.stop().await;
}

#[tokio::test]
async fn sms_relay_rate_limit_30_per_minute_per_token() {
    let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
    let srv = start(Start {
        clock: Some(clock.clone()),
        ..Start::default()
    })
    .await;
    let p = srv.port;
    assert_eq!((SMS_RATE_LIMIT, SMS_RATE_WINDOW_MS), (30, 60_000));
    let ph = h(&[bearer(PHONE)]);
    let post = |n: String| {
        let ph = ph.clone();
        async move {
            post_json(
                p,
                "/api/sms",
                &refs(&ph),
                &json!({ "from": "Example", "text": format!("nothing here {n}") }).to_string(),
            )
            .await
            .status
        }
    };
    for i in 0..30 {
        assert_eq!(post(i.to_string()).await, 200, "request {}", i + 1);
    }
    let limited = post_json(
        p,
        "/api/sms",
        &refs(&ph),
        "{\"from\":\"Microsoft\",\"text\":\"Code 8312\"}",
    )
    .await;
    assert_eq!(limited.status, 429);
    assert_eq!(limited.body["error"], "rate_limited");
    assert_eq!(limited.header("retry-after"), Some("60"));
    assert_eq!(
        srv.store.recent().len(),
        0,
        "a limited request is not ingested"
    );

    // other endpoints are not limited
    assert_eq!(get(p, "/api/codes", &refs(&ph)).await.status, 200);
    // a wrong token is still 401, not 429
    let n = h(&[bearer("nope")]);
    assert_eq!(
        request(p, "POST", "/api/sms", &refs(&n), None).await.status,
        401
    );

    clock.fetch_add(59_999, Ordering::SeqCst);
    assert_eq!(post("late".into()).await, 429);
    clock.fetch_add(1, Ordering::SeqCst);
    assert_eq!(post("next".into()).await, 200);
    srv.stop().await;
}

#[tokio::test]
async fn sms_relay_keeps_only_code_sender_and_service() {
    let srv = default_server().await;
    let p = srv.port;
    let text = "Ihr Microsoft-Sicherheitscode lautet 8312. Geheimer Satz violet-walrus-91. Nicht weitergeben.";
    let ph = h(&[bearer(PHONE)]);
    let r = post_json(
        p,
        "/api/sms",
        &refs(&ph),
        &json!({ "from": "Microsoft", "text": text, "receivedAt": codehop_companion::util::now_ms() }).to_string(),
    )
    .await;
    assert_eq!(r.status, 200);
    let item = srv.store.recent().remove(0);
    assert_eq!(item.code, "8312");
    assert_eq!(item.from, "Microsoft");
    // Only these fields are kept (the store's own JSON shape, with the extension-only fields left out)
    let stored = serde_json::to_value(&item).unwrap();
    let mut names: Vec<&String> = stored.as_object().unwrap().keys().collect();
    names.sort();
    assert_eq!(
        names,
        [
            "addedAt",
            "autoSubmit",
            "code",
            "confidence",
            "domains",
            "expiresAt",
            "finance",
            "from",
            "id",
            "receivedAt",
            "serviceId",
            "serviceName",
            "source",
            "used",
            "usedAt"
        ]
    );
    assert_eq!(item.service_id.as_deref(), Some("microsoft"));
    let listed = get(p, "/api/codes", &refs(&ph)).await.body;
    for place in [stored.to_string(), r.body.to_string(), listed.to_string()] {
        for word in [
            "violet-walrus-91",
            "Geheimer",
            "Sicherheitscode",
            "weitergeben",
        ] {
            assert!(!place.contains(word), "\"{word}\" kept in {place}");
        }
        assert!(!place.contains("preview"), "no preview field");
    }
    let mut keys: Vec<String> = r.body["code"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "autoSubmit",
            "code",
            "confidence",
            "domains",
            "expiresAt",
            "finance",
            "from",
            "id",
            "receivedAt",
            "serviceId",
            "serviceName",
            "source",
            "used"
        ]
    );
    assert_eq!(r.body["code"]["confidence"], 0.5);
    srv.stop().await;
}

#[tokio::test]
async fn a_request_target_that_does_not_parse_is_answered() {
    let srv = default_server().await;
    let line = raw_status_line(
        srv.port,
        "GET http://[ HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(line.contains(" 404 "), "{line}");
    let upgrade =
        "GET http://[ HTTP/1.1\r\nHost: x\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\r\n";
    let line = raw_status_line(srv.port, upgrade).await;
    assert!(line.contains(" 401 "), "{line}");
    let line = raw_status_line(srv.port, "NONSENSE\r\n\r\n").await;
    assert!(line.contains(" 400 "), "{line}");
    assert_eq!(get(srv.port, "/health", &[]).await.status, 200);
    srv.stop().await;
}

#[tokio::test]
async fn keep_alive_serves_several_requests_on_one_connection() {
    let srv = default_server().await;
    let mut s = TcpStream::connect(("127.0.0.1", srv.port)).await.unwrap();
    let req = format!(
        "GET /health HTTP/1.1\r\nHost: x\r\n\r\nPOST /api/nudge HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {PHONE}\r\nContent-Length: 2\r\n\r\n{{}}GET /api/codes HTTP/1.1\r\nHost: x\r\nX-Token: {PHONE}\r\nConnection: close\r\n\r\n"
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut out = Vec::new();
    s.read_to_end(&mut out).await.unwrap();
    let text = String::from_utf8_lossy(&out);
    assert_eq!(text.matches("HTTP/1.1 200 OK").count(), 3, "{text}");
    assert!(text.ends_with("{\"codes\":[]}"));
    srv.stop().await;
}

#[tokio::test]
async fn websocket_message_over_16k_closes_with_1009() {
    let srv = default_server().await;
    let mut c = ws_open(srv.port, EXT, None).await;
    c.ws.send_raw_text(&"x".repeat(17 * 1024)).await;
    use futures_util::StreamExt;
    let mut code = None;
    while let Ok(Some(msg)) =
        tokio::time::timeout(std::time::Duration::from_secs(3), c.ws.next()).await
    {
        match msg {
            Ok(tokio_tungstenite::tungstenite::Message::Close(f)) => {
                code = f.map(|f| u16::from(f.code));
                break;
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    assert_eq!(code, Some(1009));
    assert_eq!(get(srv.port, "/health", &[]).await.status, 200);
    let again = ws_open(srv.port, EXT, None).await;
    assert_eq!(again.messages[0]["type"], "hello");
    srv.stop().await;
}

#[tokio::test]
async fn an_sms_posted_to_the_server_is_not_logged_in_clear() {
    let (log, lines) = Log::capture();
    let srv = start(Start {
        log,
        ..Start::default()
    })
    .await;
    let ph = h(&[bearer(PHONE)]);
    let body = json!({ "from": "+4915112345678", "text": "Code 640215 for Example. Body marker amber-lynx-55." }).to_string();
    assert_eq!(
        post_json(srv.port, "/api/sms", &refs(&ph), &body)
            .await
            .status,
        200
    );
    let out = lines.lock().unwrap().join("\n");
    assert!(
        out.contains(&redact_code("640215")),
        "the redacted code should be logged:\n{out}"
    );
    assert!(
        !out.contains("640215"),
        "the full code leaked into the log:\n{out}"
    );
    for s in ["amber-lynx-55", "Body marker"] {
        assert!(
            !out.contains(s),
            "message text \"{s}\" leaked into the log:\n{out}"
        );
    }
    srv.stop().await;
}

#[tokio::test]
async fn the_port_in_use_is_reported_as_addr_in_use() {
    let srv = default_server().await;
    let e = codehop_companion::server::bind("127.0.0.1", srv.port)
        .await
        .unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::AddrInUse);
    srv.stop().await;
}

// ------------------------------------------------------------------------------------ decisions of codehop-core

#[tokio::test]
async fn core_sms_from_microsoft_is_matched_and_trusted() {
    let srv = default_server().await;
    let ph = h(&[bearer(PHONE)]);
    let body = json!({ "from": "Microsoft", "text": "Ihr Microsoft-Sicherheitscode lautet 8312" })
        .to_string();
    let r = post_json(srv.port, "/api/sms", &refs(&ph), &body).await;
    assert_eq!(r.body["code"]["serviceId"], "microsoft");
    assert_eq!(r.body["code"]["finance"], false);
    assert_eq!(r.body["code"]["autoSubmit"], true);
    let tan = json!({ "from": "Microsoft", "text": "Ihre mTAN für die Überweisung lautet 482913" })
        .to_string();
    let r = post_json(srv.port, "/api/sms", &refs(&ph), &tan).await;
    assert_eq!(r.body["code"]["finance"], true);
    assert_eq!(r.body["code"]["autoSubmit"], false);
    srv.stop().await;
}
