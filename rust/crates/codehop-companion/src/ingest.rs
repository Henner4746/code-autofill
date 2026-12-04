//! The common path for every source: message -> code + origin -> store, and the log line for it.
//!
//! The decisions (extraction, sender verification, service lookup, auto-submit and finance flags) are
//! codehop-core's; this module only adapts the companion's message to them and logs the result without the code.

use crate::log::{Log, redact_code};
use crate::store::{CodeStore, Item};

/// A message as a source hands it on. `text` and `subject` are dropped after the code was taken out of them.
#[derive(Clone, Debug, Default)]
pub struct Message {
    /// "sms", "gmail" or "outlook"
    pub source: &'static str,
    pub id: Option<String>,
    pub from: String,
    pub from_name: String,
    pub subject: String,
    pub text: String,
    pub received_at: Option<i64>,
    pub auth_results: Vec<String>,
    pub spam: bool,
    /// What [`extract`] returned for [`message_text`] of this message, when the source already ran it (Outlook
    /// does, to decide whether to load the headers). Used only if its text is exactly this message's text.
    pub extracted: Option<(String, Option<Found>)>,
}

/// A code found in a text.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub code: String,
    pub confidence: f64,
    pub origin_domain: Option<String>,
}

/// The text a code is searched in: subject and body, joined by a newline (empty parts left out).
pub fn message_text(msg: &Message) -> String {
    [msg.subject.as_str(), msg.text.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Searches a text for a code.
pub fn extract(text: &str) -> Option<Found> {
    core_bridge::extract_code(text)
}

/// Runs a message through the decisions and into the store. Logs the redacted code, never the code or the text.
pub fn ingest(store: &CodeStore, msg: &Message, log: &Log) -> Option<Item> {
    let full = message_text(msg);
    let found = match &msg.extracted {
        Some((text, found)) if *text == full => found.clone(),
        _ => extract(&full),
    }?;
    let entry = core_bridge::decide(msg, &full, &found);
    let item = store.add(entry)?;
    let sender = item
        .service_name
        .clone()
        .unwrap_or_else(|| item.from.clone());
    let domains = if item.domains.is_empty() {
        "-".to_string()
    } else {
        item.domains.join(", ")
    };
    log.info(crate::t!(
        "ingest.code",
        source = item.source,
        sender = sender,
        code = redact_code(&item.code),
        domains = domains,
        auto = crate::t!(if item.auto_submit {
            "common.yes"
        } else {
            "common.no"
        }),
    ));
    Some(item)
}

// TODO(core): replace with codehop_core::{extract, policy} once their API is settled (core-requests.md, items 1-3).
mod core_bridge {
    use super::{Found, Message};
    use crate::store::NewCode;

    pub fn extract_code(text: &str) -> Option<Found> {
        let bytes = text.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i].is_ascii_digit() && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) {
                let start = i;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                let len = i - start;
                let boundary = i == bytes.len() || !bytes[i].is_ascii_alphanumeric();
                if (4..=8).contains(&len) && boundary {
                    return Some(Found {
                        code: text[start..i].to_string(),
                        confidence: 1.0,
                        origin_domain: None,
                    });
                }
            } else {
                i += 1;
            }
        }
        None
    }

    pub fn decide(msg: &Message, full: &str, found: &Found) -> NewCode {
        let lower = full.to_lowercase();
        let finance = ["tan", "überweisung", "zahlung", "payment", "transaction"]
            .iter()
            .any(|w| lower.contains(w));
        NewCode {
            code: found.code.clone(),
            source: msg.source.to_string(),
            from: if msg.from_name.is_empty() {
                msg.from.clone()
            } else {
                format!("{} <{}>", msg.from_name, msg.from)
            },
            service_id: None,
            service_name: None,
            domains: Vec::new(),
            auto_submit: false,
            finance,
            confidence: found.confidence,
            received_at: msg.received_at,
            dedupe_key: msg.id.as_ref().map(|id| format!("{}|{id}", msg.source)),
        }
    }
}
