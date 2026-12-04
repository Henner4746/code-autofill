//! Port of companion/test/outlook.test.js, plus the Microsoft sign-in (auth code with PKCE, refresh tokens), all
//! against a fake Graph and token endpoint on 127.0.0.1 (tests/common/fake_graph.rs).

mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use codehop_companion::ingest::{self, Message};
use codehop_companion::log::Log;
use codehop_companion::sources::Source;
use codehop_companion::sources::msauth::{self, MemoryCache, MsalTokens, StaticToken, TokenSource};
use codehop_companion::sources::outlook::{Outlook, OutlookOptions, start_outlook};
use codehop_companion::store::CodeStore;
use codehop_companion::t;
use codehop_companion::util::now_ms;
use common::fake_graph::{FakeGraph, iso};
use serde_json::{Value, json};

const AR_PASS: &str = "mx.outlook.com; dkim=pass header.d=example.com; dmarc=pass action=none header.from=example.com";

struct Run {
    graph: FakeGraph,
    got: Arc<Mutex<Vec<Message>>>,
    warnings: Arc<Mutex<Vec<String>>>,
}

fn start(r: &Run, poll_seconds: f64) -> Outlook {
    let got = r.got.clone();
    let w = r.warnings.clone();
    let log = Log::new(move |level, line| {
        if level != codehop_companion::log::Level::Info {
            w.lock().unwrap().push(line.to_string());
        }
    });
    start_outlook(OutlookOptions {
        poll_seconds,
        // every nudge starts a poll at once
        burst_seconds: 0.0,
        burst_interval_seconds: 3600.0,
        on_message: Arc::new(move |m| got.lock().unwrap().push(m)),
        log,
        tokens: Arc::new(StaticToken("token".into())),
        graph: r.graph.base(),
    })
}

async fn new_run() -> Run {
    Run {
        graph: FakeGraph::start().await,
        got: Arc::new(Mutex::new(Vec::new())),
        warnings: Arc::new(Mutex::new(Vec::new())),
    }
}

async fn until(check: impl Fn() -> bool, ms: u64) {
    let end = tokio::time::Instant::now() + Duration::from_millis(ms);
    while !check() {
        assert!(tokio::time::Instant::now() < end, "timed out");
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
}

/// Waits until Graph has had nothing in flight for a moment, i.e. the poll is over.
async fn settled(g: &FakeGraph) {
    loop {
        until(
            || g.inflight.load(std::sync::atomic::Ordering::SeqCst) == 0,
            3000,
        )
        .await;
        let n = g.requests().len();
        tokio::time::sleep(Duration::from_millis(40)).await;
        if g.inflight.load(std::sync::atomic::Ordering::SeqCst) == 0 && g.requests().len() == n {
            return;
        }
    }
}

fn len(r: &Run) -> usize {
    r.got.lock().unwrap().len()
}

#[tokio::test]
async fn outlook_one_extraction_per_mail_headers_only_for_mails_with_a_code() {
    let r = new_run().await;
    let g = &r.graph;
    let at = iso(now_ms() - 1000);
    let pass = json!([{ "name": "Authentication-Results", "value": AR_PASS }]);
    g.add(
        "inbox",
        "a",
        "noreply@example.com",
        "Sender",
        "Your code",
        "Your verification code is 482913.",
        &at,
        pass.clone(),
    );
    g.add(
        "inbox",
        "b",
        "noreply@example.com",
        "Sender",
        "",
        "Ihr Bestätigungscode: 551203",
        &at,
        pass.clone(),
    );
    let ms = "account-security-noreply@accountprotection.microsoft.com";
    g.add(
        "inbox",
        "c",
        ms,
        "Sender",
        "Microsoft account security code",
        "",
        &at,
        json!([]),
    );
    g.add(
        "inbox",
        "d",
        ms,
        "Sender",
        "Microsoft account security code 7319",
        "Security code: 731904",
        &at,
        json!([]),
    );
    g.add(
        "inbox",
        "e",
        "news@shop.example",
        "Sender",
        "Winter sale",
        "Up to 50% off everything until Sunday.",
        &at,
        pass.clone(),
    );
    g.add(
        "junkemail",
        "f",
        "noreply@example.com",
        "Sender",
        "Code",
        "Login code 908172",
        &at,
        pass.clone(),
    );
    g.add(
        "inbox",
        "g",
        "noreply@example.com",
        "Sender",
        "Sign-in code 664422",
        "",
        &at,
        json!([{ "name": "Authentication-Results", "value": "mx.outlook.com; dmarc=fail header.from=example.com" }]),
    );
    let outlook = start(&r, 3600.0);
    until(|| len(&r) == 7, 3000).await;
    settled(g).await;
    outlook.stop();

    let got = r.got.lock().unwrap().clone();
    // Headers were loaded exactly for the mails a code was found in
    let mut header_ids: Vec<String> = g
        .requests()
        .iter()
        .filter(|q| q.kind == "headers")
        .map(|q| {
            q.url
                .split("/messages/")
                .nth(1)
                .unwrap()
                .split('?')
                .next()
                .unwrap()
                .to_string()
        })
        .collect();
    header_ids.sort();
    let mut with_code: Vec<String> = got
        .iter()
        .filter(|m| ingest::extract(&ingest::message_text(m)).is_some())
        .map(|m| m.id.clone().unwrap())
        .collect();
    with_code.sort();
    assert_eq!(header_ids, with_code);

    let store = CodeStore::default();
    let fresh = CodeStore::default();
    let quiet = Log::quiet();
    let mut by_id = std::collections::HashMap::new();
    for m in &got {
        let (text, found) = m.extracted.clone().expect("the extraction is handed on");
        assert_eq!(text, ingest::message_text(m));
        assert_eq!(found, ingest::extract(&text));
        let item = ingest::ingest(&store, m, &quiet);
        // ingest() without the handed-over result decides the same for every mail
        let plain = Message {
            extracted: None,
            ..m.clone()
        };
        let again = ingest::ingest(&fresh, &plain, &quiet);
        assert_eq!(
            item.as_ref().map(|i| &i.code),
            again.as_ref().map(|i| &i.code)
        );
        if let (Some(a), Some(b)) = (&item, &again) {
            assert_eq!(
                (a.auto_submit, a.finance, &a.domains),
                (b.auto_submit, b.finance, &b.domains)
            );
        }
        by_id.insert(m.id.clone().unwrap(), item);
    }
    let code = |id: &str| by_id[id].as_ref().map(|i| i.code.clone());
    assert_eq!(code("a").as_deref(), Some("482913"));
    assert_eq!(code("b").as_deref(), Some("551203"));
    assert_eq!(code("c"), None);
    assert_eq!(code("d").as_deref(), Some("731904"));
    assert_eq!(code("e"), None);
    let auto = |id: &str| by_id[id].as_ref().unwrap().auto_submit;
    assert!(auto("a"), "dmarc=pass, aligned");
    assert!(
        auto("d"),
        "Microsoft's own mail without Authentication-Results"
    );
    assert!(!auto("f"), "junk");
    assert!(!auto("g"), "dmarc=fail");
    let d = got.iter().find(|m| m.id.as_deref() == Some("a")).unwrap();
    assert_eq!(d.auth_results, [AR_PASS]);
    assert!(
        got.iter()
            .find(|m| m.id.as_deref() == Some("f"))
            .unwrap()
            .spam
    );
}

#[tokio::test]
async fn outlook_bodies_of_mails_already_handed_on_are_not_loaded_again() {
    let r = new_run().await;
    let g = &r.graph;
    let now = now_ms();
    for i in 0..3 {
        g.add(
            "inbox",
            &format!("old{i}"),
            "news@shop.example",
            "Sender",
            &format!("News {i}"),
            &"x".repeat(20_000),
            &iso(now - 30_000 + i * 1000),
            json!([]),
        );
    }
    g.add(
        "junkemail",
        "junk0",
        "spam@spam.example",
        "Sender",
        "Spam",
        &"y".repeat(5000),
        &iso(now - 20_000),
        json!([]),
    );
    let outlook = start(&r, 3600.0);
    until(|| len(&r) == 4, 3000).await;
    settled(g).await;
    // First poll: nothing seen yet, so one request per folder with the bodies
    let reqs = g.requests();
    assert_eq!(reqs.len(), 2);
    for q in &reqs {
        assert_eq!(
            (q.kind.as_str(), q.select().as_deref()),
            ("list", Some("id,from,subject,body,receivedDateTime"))
        );
        assert_eq!(
            q.prefer.as_deref(),
            Some("outlook.body-content-type=\"text\"")
        );
    }
    let order: Vec<(String, bool)> = r
        .got
        .lock()
        .unwrap()
        .iter()
        .map(|m| (m.id.clone().unwrap(), m.spam))
        .collect();
    assert_eq!(
        order,
        [
            ("junk0".to_string(), true),
            ("old0".into(), false),
            ("old1".into(), false),
            ("old2".into(), false)
        ]
    );

    // Nothing new: only ids and dates, a few hundred bytes
    g.reset_counters();
    outlook.nudge();
    settled(g).await;
    let reqs = g.requests();
    assert_eq!(reqs.len(), 2);
    assert!(
        reqs.iter()
            .all(|q| q.select().as_deref() == Some("id,receivedDateTime"))
    );
    assert!(g.bytes_sent() < 2000, "{} bytes", g.bytes_sent());
    assert_eq!(len(&r), 4);

    // One new code mail: its folder is listed again from its date, with the body; headers for it alone
    g.reset_counters();
    let fresh_at = iso(now);
    g.add(
        "inbox",
        "new1",
        "noreply@example.com",
        "Example",
        "Your code",
        "Your verification code is 482913.",
        &fresh_at,
        json!([{ "name": "Authentication-Results", "value": AR_PASS }]),
    );
    outlook.nudge();
    until(|| len(&r) == 5, 3000).await;
    settled(g).await;
    let mut kinds: Vec<String> = g.requests().iter().map(|q| q.kind.clone()).collect();
    kinds.sort();
    assert_eq!(kinds, ["headers", "list", "list", "list"]);
    let bodies: Vec<_> = g
        .requests()
        .into_iter()
        .filter(|q| q.select().as_deref() == Some("id,from,subject,body,receivedDateTime"))
        .collect();
    assert_eq!(bodies.len(), 1);
    assert!(bodies[0].url.contains("mailFolders/inbox/"));
    assert_eq!(
        bodies[0].filter().unwrap(),
        format!(
            "receivedDateTime ge {}",
            codehop_companion::util::iso_millis(now / 1000 * 1000)
        )
    );
    assert!(g.bytes_sent() < 5000, "{} bytes", g.bytes_sent());
    let m = r.got.lock().unwrap()[4].clone();
    assert_eq!(m.id.as_deref(), Some("new1"));
    assert_eq!(
        (m.from.as_str(), m.from_name.as_str()),
        ("noreply@example.com", "Example")
    );
    assert_eq!(
        (m.subject.as_str(), m.text.as_str()),
        ("Your code", "Your verification code is 482913.")
    );
    assert!(!m.spam);
    assert_eq!(m.auth_results, [AR_PASS]);
    assert_eq!(m.received_at, Some(now / 1000 * 1000));
    assert_eq!(m.extracted.unwrap().1.unwrap().code, "482913");
    outlook.stop();
}

#[tokio::test]
async fn outlook_an_unseen_mail_older_than_seen_ones_is_still_read() {
    let r = new_run().await;
    let g = &r.graph;
    let now = now_ms();
    g.add(
        "inbox",
        "seen",
        "a@example.com",
        "A",
        "Seen",
        "one",
        &iso(now - 5000),
        json!([]),
    );
    let outlook = start(&r, 3600.0);
    until(|| len(&r) == 1, 3000).await;
    settled(g).await;
    // Moved into the inbox later, with its original (older) date
    g.add(
        "inbox",
        "moved",
        "b@example.com",
        "B",
        "Code 551203",
        "Code 551203",
        &iso(now - 9000),
        json!([]),
    );
    g.reset_counters();
    outlook.nudge();
    until(|| len(&r) == 2, 3000).await;
    settled(g).await;
    let got = r.got.lock().unwrap().clone();
    assert_eq!(got[1].id.as_deref(), Some("moved"));
    assert_eq!(
        got.iter()
            .filter(|m| m.id.as_deref() == Some("seen"))
            .count(),
        1
    );
    outlook.stop();
}

#[tokio::test]
async fn outlook_throttling_pauses_polling_and_a_mail_missed_meanwhile_comes_later() {
    let r = new_run().await;
    let g = &r.graph;
    g.add(
        "inbox",
        "a",
        "a@example.com",
        "A",
        "A",
        "a",
        &iso(now_ms() - 5000),
        json!([]),
    );
    let outlook = start(&r, 3600.0);
    until(|| len(&r) == 1, 3000).await;
    settled(g).await;

    // The body request of a new mail is throttled: the mail is not marked seen
    g.add(
        "inbox",
        "b",
        "b@example.com",
        "B",
        "Code 664422",
        "Code 664422",
        &iso(now_ms()),
        json!([]),
    );
    g.reset_counters();
    // the two id lists go through, the body list after them is throttled
    g.throttle_nth(3, 429, 1);
    let t0 = tokio::time::Instant::now();
    outlook.nudge();
    settled(g).await;
    assert_eq!(len(&r), 1);
    assert_eq!(g.requests().last().unwrap().status, 429);
    assert_eq!(
        outlook.status()[0],
        codehop_companion::sources::SourceStatus {
            folder: "outlook".into(),
            state: t!("state.error"),
            error: Some(t!("outlook.throttled", status = 429, seconds = 1)),
        }
    );
    assert_eq!(r.warnings.lock().unwrap().len(), 1);

    // Within Retry-After a nudge sends nothing
    let before = g.requests().len();
    outlook.nudge();
    settled(g).await;
    assert_eq!(g.requests().len(), before);

    tokio::time::sleep_until(t0 + Duration::from_millis(1100)).await;
    outlook.nudge();
    until(|| len(&r) == 2, 3000).await;
    assert_eq!(r.got.lock().unwrap()[1].id.as_deref(), Some("b"));
    settled(g).await;
    assert_eq!(outlook.status()[0].error, None);
    outlook.stop();
}

#[tokio::test]
async fn outlook_stop_aborts_the_poll_in_flight_nothing_is_handed_on_and_no_poll_follows() {
    let r = new_run().await;
    let g = &r.graph;
    g.add(
        "inbox",
        "a",
        "a@example.com",
        "A",
        "Code 482913",
        "Code 482913",
        &iso(now_ms() - 5000),
        json!([]),
    );
    g.hold();
    let outlook = start(&r, 0.02);
    until(
        || g.inflight.load(std::sync::atomic::Ordering::SeqCst) == 2,
        3000,
    )
    .await;
    outlook.stop();
    // the held requests were aborted
    until(
        || g.inflight.load(std::sync::atomic::Ordering::SeqCst) == 0,
        1000,
    )
    .await;
    g.release();
    // pollSeconds is 0.02: a timer that survived stop() would have polled several times
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(len(&r), 0);
    assert!(g.requests().is_empty(), "no request got an answer");
    assert!(r.warnings.lock().unwrap().is_empty());
    assert_ne!(outlook.status()[0].state, t!("state.error"));
    outlook.nudge(); // after stop() a nudge does nothing either
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(g.inflight.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert!(g.requests().is_empty());
}

#[tokio::test]
async fn outlook_an_expired_sign_in_is_reported() {
    struct Expired;
    impl TokenSource for Expired {
        fn access_token(&self) -> msauth::BoxFuture<'_, Result<String, msauth::AuthError>> {
            Box::pin(async {
                Err(msauth::AuthError {
                    needs_login: true,
                    message: "invalid_grant: AADSTS70000".into(),
                })
            })
        }
    }
    let r = new_run().await;
    let got = r.got.clone();
    let outlook = start_outlook(OutlookOptions {
        poll_seconds: 3600.0,
        burst_seconds: 0.0,
        burst_interval_seconds: 3600.0,
        on_message: Arc::new(move |m| got.lock().unwrap().push(m)),
        log: Log::quiet(),
        tokens: Arc::new(Expired),
        graph: r.graph.base(),
    });
    until(|| outlook.status()[0].state == t!("state.error"), 3000).await;
    assert_eq!(outlook.status()[0].error, Some(t!("outlook.loginExpired")));
    outlook.stop();
}

// --------------------------------------------------------------------------------------- Microsoft sign-in

fn token_answer(rt: &str) -> Value {
    use codehop_companion::util::base64url;
    json!({
        "token_type": "Bearer",
        "access_token": format!("at-{rt}"),
        "expires_in": 3600,
        "refresh_token": rt,
        "client_info": base64url(br#"{"uid":"00000000-0000-0000-1111-222222222222","utid":"9188040d-6c67-4c5b-b112-36a304b66dad"}"#),
        "id_token": format!("e30.{}.sig", base64url(br#"{"preferred_username":"someone@outlook.com","oid":"oid-1"}"#)),
    })
}

fn form_value(form: &str, name: &str) -> Option<String> {
    form_urlencoded::parse(form.as_bytes())
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.into_owned())
}

#[tokio::test]
async fn sign_in_with_pkce_stores_the_account_and_refreshes_tokens() {
    const CLIENT: &str = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0";
    let g = FakeGraph::start().await;
    g.state.lock().unwrap().token_answers =
        vec![(200, token_answer("rt-1")), (200, token_answer("rt-2"))];
    let cache = Arc::new(MemoryCache::default());
    let opened = Arc::new(Mutex::new(String::new()));
    let o = opened.clone();
    // The "browser": follows the redirect with a code and the state it was given
    let browser = move |url: &str| {
        *o.lock().unwrap() = url.to_string();
        let u = url::Url::parse(url).unwrap();
        let q = |n: &str| {
            u.query_pairs()
                .find(|(k, _)| k == n)
                .map(|(_, v)| v.into_owned())
                .unwrap()
        };
        let target = format!("{}/?code=the-code&state={}", q("redirect_uri"), q("state"));
        tokio::spawn(async move {
            let port: u16 = target
                .split(':')
                .nth(2)
                .unwrap()
                .split('/')
                .next()
                .unwrap()
                .parse()
                .unwrap();
            let path = target
                .split_once(&format!(":{port}"))
                .unwrap()
                .1
                .to_string();
            let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port))
                .await
                .unwrap();
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            s.write_all(format!("GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n").as_bytes())
                .await
                .unwrap();
            let mut out = Vec::new();
            let _ = s.read_to_end(&mut out).await;
        });
    };
    let user = msauth::login_interactive(CLIENT, &g.authority(), cache.as_ref(), &browser)
        .await
        .unwrap();
    assert_eq!(user, "someone@outlook.com");

    let url = url::Url::parse(&opened.lock().unwrap()).unwrap();
    assert_eq!(url.path(), "/consumers/oauth2/v2.0/authorize");
    let q = |n: &str| {
        url.query_pairs()
            .find(|(k, _)| k == n)
            .map(|(_, v)| v.into_owned())
    };
    assert_eq!(q("client_id").as_deref(), Some(CLIENT));
    assert_eq!(q("code_challenge_method").as_deref(), Some("S256"));
    assert!(q("redirect_uri").unwrap().starts_with("http://localhost:"));
    assert!(
        q("scope")
            .unwrap()
            .contains("https://graph.microsoft.com/Mail.Read")
    );
    assert!(q("scope").unwrap().contains("offline_access"));

    // The code was exchanged with the PKCE verifier that matches the challenge
    let form = g.state.lock().unwrap().token_forms[0].clone();
    assert_eq!(
        form_value(&form, "grant_type").as_deref(),
        Some("authorization_code")
    );
    assert_eq!(form_value(&form, "code").as_deref(), Some("the-code"));
    let verifier = form_value(&form, "code_verifier").unwrap();
    let challenge =
        codehop_companion::util::base64url(&codehop_companion::util::sha256(verifier.as_bytes()));
    assert_eq!(q("code_challenge").unwrap(), challenge);

    // The sign-in is stored in MSAL's shape; the companion's token source refreshes from it
    let stored = cache.0.lock().unwrap().clone().unwrap();
    assert!(msauth::signed_in(Some(&stored)));
    let tokens = MsalTokens::new(CLIENT, &g.authority(), cache.clone());
    assert_eq!(tokens.access_token().await.unwrap(), "at-rt-2");
    // cached in memory: no second request
    assert_eq!(tokens.access_token().await.unwrap(), "at-rt-2");
    let forms = g.state.lock().unwrap().token_forms.clone();
    assert_eq!(forms.len(), 2);
    assert_eq!(
        form_value(&forms[1], "grant_type").as_deref(),
        Some("refresh_token")
    );
    assert_eq!(
        form_value(&forms[1], "refresh_token").as_deref(),
        Some("rt-1")
    );
    // the rotated refresh token was kept
    let stored = cache.0.lock().unwrap().clone().unwrap();
    assert_eq!(
        msauth::read_cache(&stored, CLIENT).unwrap().refresh_token,
        "rt-2"
    );
}

#[tokio::test]
async fn refresh_rejected_with_invalid_grant_needs_a_new_sign_in() {
    let g = FakeGraph::start().await;
    g.state.lock().unwrap().token_answers = vec![(
        400,
        json!({ "error": "invalid_grant", "error_description": "AADSTS70000: The grant is expired." }),
    )];
    let cache = Arc::new(MemoryCache::default());
    let empty = MsalTokens::new("c", &g.authority(), cache.clone());
    let e = empty.access_token().await.unwrap_err();
    assert!(e.needs_login, "no account at all");
    *cache.0.lock().unwrap() = Some(
        r#"{"Account":{"a":{"home_account_id":"h","username":"u"}},"RefreshToken":{"r":{"home_account_id":"h","client_id":"c","secret":"old"}}}"#.into(),
    );
    let e = MsalTokens::new("c", &g.authority(), cache)
        .access_token()
        .await
        .unwrap_err();
    assert!(e.needs_login);
    assert!(e.message.contains("AADSTS70000"));
}
