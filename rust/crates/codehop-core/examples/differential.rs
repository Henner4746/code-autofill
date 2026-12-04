//! Runs one codehop-core function over many inputs, for differential tests against the JavaScript originals
//! (see `tools/differential.js`).
//!
//! ```text
//! cargo run --release --example differential -- <mode> [year] < inputs.jsonl > outputs.jsonl
//! ```
//!
//! Every input line is a JSON value, every output line the JSON result:
//! - `extract <year>`: text -> `{code, confidence, kind, originDomain?}` or null
//! - `normalize`: text -> text
//! - `registrable`: host -> domain or null
//! - `auth`: header -> `[{method, result, props}]`
//! - `payment`: text -> bool
//! - `sms_sender`, `by_text`: text -> service id or null
//! - `origin`: `{source, from, text, originDomain}` -> `{service, domains}`
//! - `pairing_url`, `token`: text -> bool

use std::io::{BufRead, Write};

use codehop_core::{Services, Source, extract, mailauth, origin, pairing, policy};
use serde_json::{Value, json};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).map(String::as_str).unwrap_or("extract");
    let year: i32 = args.get(2).and_then(|y| y.parse().ok()).unwrap_or(2026);
    let services = Services::shared();
    let stdin = std::io::stdin();
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    for line in stdin.lock().lines() {
        let line = line.expect("stdin");
        if line.is_empty() {
            continue;
        }
        let input: Value = serde_json::from_str(&line).expect("one JSON value per line");
        let text = input.as_str().unwrap_or("");
        let result = match mode {
            "extract" => serde_json::to_value(extract::extract_code_for_year(text, year)).unwrap(),
            "normalize" => json!(extract::normalize(text)),
            "registrable" => json!(origin::registrable(text)),
            "auth" => serde_json::to_value(mailauth::parse_auth_results(text)).unwrap(),
            "payment" => json!(policy::payment_context(text)),
            "sms_sender" => json!(services.by_sms_sender(text).map(|s| s.id.clone())),
            "by_text" => json!(services.by_text(text).map(|s| s.id.clone())),
            "origin" => {
                let source: Source =
                    serde_json::from_value(input["source"].clone()).unwrap_or(Source::Sms);
                let o = services.resolve_origin(
                    source,
                    input["from"].as_str().unwrap_or(""),
                    input["text"].as_str().unwrap_or(""),
                    input["originDomain"].as_str(),
                );
                json!({ "service": o.service.map(|s| s.id.clone()), "domains": o.domains })
            }
            "ingest" => {
                // year: here the current time in epoch milliseconds
                let now = args.get(2).and_then(|y| y.parse().ok()).unwrap_or(0);
                let msg: codehop_core::Message =
                    serde_json::from_value(input.clone()).expect("message");
                let mut store = codehop_core::CodeStore::new();
                match policy::ingest(services, &mut store, &msg, None, "x".into(), now) {
                    None => Value::Null,
                    Some(c) => json!({
                        "code": c.code, "from": c.from, "domains": c.domains, "autoSubmit": c.auto_submit,
                        "finance": c.finance, "serviceId": c.service_id,
                    }),
                }
            }
            "pairing_url" => json!(pairing::is_pairing_url(text)),
            "token" => json!(pairing::token_ok(text)),
            other => panic!("unknown mode {other}"),
        };
        writeln!(out, "{result}").expect("stdout");
    }
}
