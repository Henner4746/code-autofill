//! WebAssembly bindings of `codehop-core` for the Chrome extension.
//!
//! The extension's service worker loads the module (`extension/wasm/`, built by `extension/scripts/build-wasm.js`)
//! and calls it through `extension/lib/core.js`. Structured values cross the boundary as JSON text: the core
//! already carries `serde_json`, so this adds no serialisation code, and the values are small (one message, at
//! most 20 codes). Times are JavaScript numbers (epoch milliseconds).
//!
//! Every decision is the core's; [`page`] only reads the extension's code objects with the semantics the
//! JavaScript rules had.
//!
//! The content script does not load the module: it runs in every frame of every page, where instantiating it
//! would cost time and memory on pages that never show a code field. The service worker decides for it instead
//! ([`page_view`]): each code it hands to a page carries the decisions for the tab's top-level URL as Chrome
//! reports it (`sender.tab.url`), which a page or a frame on another site cannot influence.

pub mod page;

use codehop_core::mail::{self, Message};
use codehop_core::{Services, Source, extract, mailauth, origin, policy, schedule};
use serde_json::Value;
use wasm_bindgen::prelude::*;

use page::PageCode;

fn parse(json: &str) -> Value {
    serde_json::from_str(json).unwrap_or(Value::Null)
}

fn ms(t: f64) -> i64 {
    if t.is_finite() { t as i64 } else { 0 }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|l| {
            l.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn code_of(json: &str) -> Option<PageCode> {
    PageCode::from_value(&parse(json))
}

/// A message object of the extension (`parseGmail`, `parseGraph`), read leniently: missing or `null` fields are
/// empty.
fn message(v: &Value) -> Message {
    let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    Message {
        source: match v.get("source").and_then(Value::as_str) {
            Some("gmail") => Source::Gmail,
            Some("outlook") => Source::Outlook,
            _ => Source::Sms,
        },
        id: s("id"),
        from: s("from"),
        from_name: s("fromName"),
        subject: s("subject"),
        text: s("text"),
        received_at: v.get("receivedAt").and_then(Value::as_f64).map_or(0, ms),
        auth_results: strings(v.get("authResults").unwrap_or(&Value::Null)),
        spam: v.get("spam") == Some(&Value::Bool(true)),
    }
}

fn to_json<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".into())
}

// ---------------------------------------------------------------------------------------------- extraction

/// `extractCode(text, now)`: the code in a text as JSON `{code, confidence, kind, originDomain?}`, or `null`.
#[wasm_bindgen(js_name = extractCode)]
pub fn extract_code(text: &str, now_ms: f64) -> String {
    to_json(&extract::extract_code(text, ms(now_ms)))
}

/// The code in a message's subject and body (before the costly fetch of its headers), as [`extract_code`].
#[wasm_bindgen(js_name = findCode)]
pub fn find_code(message_json: &str, now_ms: f64) -> String {
    to_json(&extract::extract_code(
        &message(&parse(message_json)).full_text(),
        ms(now_ms),
    ))
}

// ---------------------------------------------------------------------------------------------- mail

/// Gmail `users.messages.get` (`format=full`) JSON -> the message plus `skip` (sent mail or a draft).
#[wasm_bindgen(js_name = parseGmail)]
pub fn parse_gmail(gmail_json: &str, now_ms: f64) -> String {
    let g = mail::from_gmail(&parse(gmail_json), ms(now_ms));
    let mut v = serde_json::to_value(&g.message).unwrap_or(Value::Null);
    v["skip"] = Value::Bool(g.skip);
    v.to_string()
}

/// Microsoft Graph message JSON -> the message; `spam`: it was listed from the Junk Email folder.
#[wasm_bindgen(js_name = parseGraph)]
pub fn parse_graph(graph_json: &str, spam: bool, now_ms: f64) -> String {
    to_json(&mail::from_graph(&parse(graph_json), spam, ms(now_ms)))
}

/// Gmail `users.history.list` JSON -> `{ids, historyId}` of added messages (without sent mail and drafts).
#[wasm_bindgen(js_name = gmailHistory)]
pub fn gmail_history(history_json: &str) -> String {
    to_json(&mail::gmail_history(&parse(history_json)))
}

/// Authentication-Results values (topmost first) of a `[{name, value}]` header list (Graph's
/// `internetMessageHeaders`).
#[wasm_bindgen(js_name = authResultsFromHeaders)]
pub fn auth_results_from_headers(headers_json: &str) -> String {
    to_json(&mail::auth_results_from_headers(&parse(headers_json)))
}

/// Does the topmost Authentication-Results header confirm the sender domain?
#[wasm_bindgen(js_name = senderVerified)]
pub fn sender_verified(auth_results_json: &str, from_domain: Option<String>) -> bool {
    mailauth::sender_verified(&strings(&parse(auth_results_json)), from_domain.as_deref())
}

/// A message (and the code found in it, JSON or `"null"` to search it here) -> the extension's code object, or
/// `null` without a code. Service list: the built-in `services.json`.
#[wasm_bindgen(js_name = buildCode)]
pub fn build_code(message_json: &str, found_json: &str, now_ms: f64, ttl_ms: f64) -> String {
    let found = serde_json::from_str::<Option<extract::Found>>(found_json).unwrap_or(None);
    to_json(&policy::build_code(
        Services::shared(),
        &message(&parse(message_json)),
        found,
        ms(now_ms),
        ms(ttl_ms),
    ))
}

// ---------------------------------------------------------------------------------------------- origin

/// Registrable domain (eTLD+1, full Public Suffix List) of a host, mail address or URL.
#[wasm_bindgen]
pub fn registrable(host_or_domain: &str) -> Option<String> {
    origin::registrable(host_or_domain)
}

/// Host name of a page URL; a bare host name is passed through.
#[wasm_bindgen(js_name = hostOf)]
pub fn host_of(page_url: &str) -> String {
    origin::host_of(page_url)
}

/// The site (registrable domain) per-site settings are stored under, or `undefined`.
#[wasm_bindgen(js_name = siteOf)]
pub fn site_of(page_url: &str) -> Option<String> {
    origin::site_of(page_url)
}

/// Is the page on one of the sites listed?
#[wasm_bindgen(js_name = siteListed)]
pub fn site_listed(page_url: &str, sites_json: &str) -> bool {
    origin::site_listed(page_url, &strings(&parse(sites_json)))
}

/// The code was issued for this page.
#[wasm_bindgen(js_name = matchesHere)]
pub fn matches_here(code_json: &str, page_url: &str) -> bool {
    code_of(code_json).is_some_and(|c| origin::matches_here(&c.code, page_url))
}

/// The code clearly belongs to another site than this page.
#[wasm_bindgen(js_name = foreignHere)]
pub fn foreign_here(code_json: &str, page_url: &str) -> bool {
    code_of(code_json).is_some_and(|c| origin::foreign_here(&c.code, page_url))
}

/// "123456" -> "••••56".
#[wasm_bindgen(js_name = maskCode)]
pub fn mask_code(value: &str) -> String {
    origin::mask_code(value)
}

/// Digits in reading groups, as a JSON array.
#[wasm_bindgen(js_name = groupCode)]
pub fn group_code(value: &str) -> String {
    to_json(&origin::group_code(value))
}

/// What the suggestion bar shows of the code on this page: masked when it belongs to another site.
#[wasm_bindgen(js_name = displayCode)]
pub fn display_code(code_json: &str, page_url: &str) -> String {
    code_of(code_json).map_or_else(String::new, |c| origin::display_code(&c.code, page_url))
}

/// Bank, payment or TAN code?
#[wasm_bindgen(js_name = isFinance)]
pub fn is_finance(code_json: &str) -> bool {
    code_of(code_json).is_some_and(|c| origin::is_finance(&c.code))
}

/// May this code be filled in without a click? `settings_json`: `{now, maxAgeMs?}`.
#[wasm_bindgen(js_name = shouldAutoFill)]
pub fn should_auto_fill(code_json: &str, page_url: &str, settings_json: &str) -> bool {
    let s = page::settings(&parse(settings_json));
    code_of(code_json).is_some_and(|c| c.auto_fill(page_url, &s))
}

/// May this code be filled in and submitted on its own? `settings_json`: `{now, autoSubmit, noAutoSubmitSites,
/// maxAgeMs?}`.
#[wasm_bindgen(js_name = shouldAutoSubmit)]
pub fn should_auto_submit(code_json: &str, page_url: &str, settings_json: &str) -> bool {
    let s = page::settings(&parse(settings_json));
    code_of(code_json).is_some_and(|c| c.auto_submit(page_url, &s))
}

/// Everything the suggestion bar and the popup show of these codes on this page:
/// `{site, codes: [{match, foreign, display, masked, groups, autoFill, autoSubmit, deadline}]}`.
#[wasm_bindgen(js_name = pageView)]
pub fn page_view(codes_json: &str, page_url: &str, settings_json: &str) -> String {
    page::page_view(
        &parse(codes_json),
        page_url,
        &page::settings(&parse(settings_json)),
    )
    .to_string()
}

// ---------------------------------------------------------------------------------------------- the worker's codes

/// Is the code still kept (before its deadline, received less than 10 minutes ago)?
#[wasm_bindgen(js_name = codeAlive)]
pub fn code_alive(code_json: &str, now_ms: f64) -> bool {
    code_of(code_json).is_some_and(|c| c.alive(ms(now_ms)))
}

/// The code as the OS notification shows it: "12••••" for spam or unverified codes.
#[wasm_bindgen(js_name = notificationCode)]
pub fn notification_code(code_json: &str) -> String {
    code_of(code_json).map_or_else(String::new, |c| c.notification_code())
}

// ---------------------------------------------------------------------------------------------- mail burst

/// Registrable domains of the waiting tabs' hosts, without duplicates, as a JSON array.
#[wasm_bindgen(js_name = waitingDomains)]
pub fn waiting_domains(hosts_json: &str) -> String {
    to_json(&schedule::waiting_domains(&strings(&parse(hosts_json))))
}

/// Does this newly arrived code (JSON, `null`: none) end the burst for these waiting domains?
#[wasm_bindgen(js_name = endsBurst)]
pub fn ends_burst(code_json: &str, waiting_json: &str) -> bool {
    let code = parse(code_json);
    let domains = code
        .is_object()
        .then(|| strings(code.get("domains").unwrap_or(&Value::Null)));
    schedule::ends_burst(domains.as_deref(), &strings(&parse(waiting_json)))
}

/// Should the poll loop run another round? `state_json`: `{until, found}` or `null`.
#[wasm_bindgen(js_name = shouldPoll)]
pub fn should_poll(state_json: &str, now_ms: f64) -> bool {
    let v = parse(state_json);
    let state = v.is_object().then(|| schedule::BurstState {
        until: v.get("until").and_then(Value::as_f64).map_or(i64::MIN, ms),
        found: v.get("found").and_then(Value::as_bool).unwrap_or(false),
    });
    schedule::should_poll(state.as_ref(), ms(now_ms))
}

/// Version of the core in this build, for diagnostics.
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}
