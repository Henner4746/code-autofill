//! The common path for every source: message -> code + origin -> store, and the log line for it.
//!
//! The decisions (extraction, sender verification, service lookup, auto-submit and finance flags) are
//! codehop-core's; this module only adapts the companion's message to them, keeps the service list and logs the
//! result without the code.

use std::sync::OnceLock;

use codehop_core::{Services, Source};

use crate::log::{Log, redact_code};
use crate::store::{CodeStore, Item};

pub use codehop_core::extract::Found;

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

impl Message {
    fn source(&self) -> Source {
        match self.source {
            "gmail" => Source::Gmail,
            "outlook" => Source::Outlook,
            _ => Source::Sms,
        }
    }

    /// The message as codehop-core takes it.
    pub fn to_core(&self, now: i64) -> codehop_core::Message {
        codehop_core::Message {
            source: self.source(),
            id: self.id.clone().unwrap_or_default(),
            from: self.from.clone(),
            from_name: self.from_name.clone(),
            subject: self.subject.clone(),
            text: self.text.clone(),
            received_at: self.received_at.unwrap_or(now),
            auth_results: self.auth_results.clone(),
            spam: self.spam,
        }
    }
}

/// The text a code is searched in: subject and body, joined by a newline (empty parts left out).
pub fn message_text(msg: &Message) -> String {
    codehop_core::policy::message_text(&msg.subject, &msg.text)
}

/// Searches a text for a code.
pub fn extract(text: &str) -> Option<Found> {
    codehop_core::extract::extract_code(text, crate::util::now_ms())
}

static SERVICES: OnceLock<Services> = OnceLock::new();

/// The service list: the built-in one, with services.local.json merged in by [`load_services`].
pub fn services() -> &'static Services {
    SERVICES.get_or_init(Services::builtin)
}

/// Merges `services.local.json` (the first that exists of `files`) into the service list and logs what was skipped.
/// Call once, before the first message.
pub fn load_services(files: &[std::path::PathBuf], log: &Log) {
    let Some(file) = files.iter().find(|f| f.exists()) else {
        return;
    };
    let services = match std::fs::read_to_string(file) {
        Err(e) => {
            log.warn(format!("{} {e}", crate::t!("services.localUnreadable")));
            return;
        }
        Ok(text) => {
            let (services, report) = Services::with_local(text.trim_start_matches('\u{feff}'));
            if let Some(e) = &report.error {
                // The built-in list stays in use
                log.warn(format!("{} {e}", crate::t!("services.localUnreadable")));
                return;
            }
            if report.skipped > 0 {
                log.warn(crate::t!(
                    "services.localEntriesSkipped",
                    count = report.skipped
                ));
            }
            services
        }
    };
    let _ = SERVICES.set(services);
}

/// Runs a message through the decisions and into the store. Logs the redacted code, never the code or the text.
pub fn ingest(store: &CodeStore, msg: &Message, log: &Log) -> Option<Item> {
    let full = message_text(msg);
    let found = match &msg.extracted {
        Some((text, found)) if *text == full => found.clone(),
        _ => extract(&full),
    }?;
    let core_msg = msg.to_core(store.now());
    let verdict = codehop_core::policy::classify(services(), &core_msg, &found);
    let entry = codehop_core::policy::new_code(&core_msg, &found, &verdict);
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
        source = item.source.as_str(),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn capture_ingest(msgs: &[Message]) -> String {
        let (log, lines) = Log::capture();
        let store = CodeStore::default();
        for m in msgs {
            assert!(ingest(&store, m, &log).is_some(), "{m:?}");
        }
        lines.lock().unwrap().join("\n")
    }

    fn assert_clean(out: &str, code: &str, secrets: &[&str]) {
        assert!(
            out.contains(&redact_code(code)),
            "the redacted code should be logged:\n{out}"
        );
        assert!(
            !out.contains(code),
            "the full code leaked into the log:\n{out}"
        );
        for s in secrets {
            assert!(
                !out.contains(s),
                "message text \"{s}\" leaked into the log:\n{out}"
            );
        }
    }

    /// Port of redaction.test.js: ingest never logs the code or the message text, in either language.
    #[test]
    fn ingest_never_logs_the_code_or_the_text() {
        let sms = Message {
            source: "sms",
            from: "+4917612345678".into(),
            text: "Your Example verification code is 483920. Secret phrase purple-otter-42. Do not share it."
                .into(),
            ..Message::default()
        };
        let mail = Message {
            source: "gmail",
            id: Some("redaction-1".into()),
            from: "no-reply@accounts.google.com".into(),
            from_name: "Google".into(),
            subject: "Your verification code 715263".into(),
            text: "Hello, private sentence lilac-beaver-77. Your code: 715263".into(),
            auth_results: vec![
                "mx.google.com; dkim=pass header.d=accounts.google.com; dmarc=pass header.from=accounts.google.com"
                    .into(),
            ],
            ..Message::default()
        };
        let spam = Message {
            source: "outlook",
            id: Some("redaction-2".into()),
            from: "alerts@example.net".into(),
            subject: "Login code 902817 inside".into(),
            text: "Junk folder body marked teal-heron-13, code 902817".into(),
            spam: true,
            ..Message::default()
        };
        let _guard = crate::i18n::TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        for lang in ["de", "en"] {
            crate::i18n::set_lang_code(lang);
            let out = capture_ingest(&[sms.clone(), mail.clone(), spam.clone()]);
            assert_clean(
                &out,
                "483920",
                &["purple-otter-42", "Secret phrase", &sms.text],
            );
            assert_clean(
                &out,
                "715263",
                &["lilac-beaver-77", &mail.subject, "Hello, private"],
            );
            assert_clean(&out, "902817", &["teal-heron-13", &spam.subject]);
        }
    }

    #[test]
    fn a_handed_over_extraction_is_used_only_for_exactly_the_same_text() {
        let msg = Message {
            source: "gmail",
            from: "a@example.com".into(),
            subject: "S".into(),
            text: "Your code is 123456".into(),
            ..Message::default()
        };
        let forged = Found {
            code: "654321".into(),
            ..extract("Your code is 123456").unwrap()
        };
        let with = Message {
            extracted: Some(("S\nYour code is 123456".into(), Some(forged))),
            ..msg.clone()
        };
        let item = ingest(&CodeStore::default(), &with, &Log::quiet()).unwrap();
        assert_eq!(item.code, "654321");
        let other = Message {
            extracted: Some(("something else".into(), None)),
            ..msg
        };
        assert_eq!(
            ingest(&CodeStore::default(), &other, &Log::quiet())
                .unwrap()
                .code,
            "123456"
        );
    }
}
