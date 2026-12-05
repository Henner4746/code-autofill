//! The code store: codes live 10 minutes in memory, are deduplicated and can be marked as used.
//!
//! Port of `companion/src/store.js` with the clock and the ids injected: every method takes `now` (epoch
//! milliseconds), [`CodeStore::add`] takes the id of the new code, and the "code" and "used" events become return
//! values ([`CodeStore::add`] returns the new code, [`CodeStore::mark_used`] says whether it was newly marked).
//! The store never prunes on its own (no timer); every method prunes first, as the original did, and the caller
//! may call [`CodeStore::prune`] periodically.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::Source;

/// Codes expire 10 minutes after they were received (kept in memory only).
pub const TTL_MS: i64 = 10 * 60 * 1000;

/// What a source hands to [`CodeStore::add`]. Message text (subject, body or a preview of them) is never stored.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewCode {
    pub code: String,
    pub source: Source,
    /// Sender as shown to the user ("Name <address>" or the address or SMS sender).
    pub from: String,
    pub service_id: Option<String>,
    pub service_name: Option<String>,
    pub domains: Vec<String>,
    pub auto_submit: bool,
    /// Bank/payment service or TAN wording: clients never use such a code without a click.
    pub finance: bool,
    pub confidence: f64,
    /// When the message arrived (provider time); `None` or 0: now.
    pub received_at: Option<i64>,
    /// Identifies the message, so the same message from IDLE and from polling is stored once.
    pub dedupe_key: Option<String>,
}

/// A stored code, in the JSON shape of the companion's API. `spam`, `verified` and `preview` are set only on codes
/// the extension builds from mail itself ([`crate::policy::build_code`]) and are left out of the JSON otherwise.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Code {
    pub id: String,
    pub code: String,
    pub source: Source,
    pub from: String,
    pub service_id: Option<String>,
    pub service_name: Option<String>,
    pub domains: Vec<String>,
    pub auto_submit: bool,
    #[serde(default)]
    pub finance: bool,
    #[serde(default)]
    pub confidence: f64,
    pub received_at: i64,
    /// When the code reached this store; `received_at` is the provider's time and can be seconds older.
    #[serde(default)]
    pub added_at: i64,
    pub expires_at: i64,
    #[serde(default)]
    pub used: bool,
    #[serde(default)]
    pub used_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spam: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
}

/// Result of [`CodeStore::mark_used`].
#[derive(Clone, Debug, PartialEq)]
pub enum MarkUsed {
    /// No such code, or it already expired.
    Unknown,
    /// Marked now: the caller emits the "used" event.
    Newly(Code),
    /// It was already used: `used_at` is kept and no event is due.
    Already(Code),
}

impl MarkUsed {
    /// The code, if it is known.
    pub fn code(&self) -> Option<&Code> {
        match self {
            MarkUsed::Unknown => None,
            MarkUsed::Newly(c) | MarkUsed::Already(c) => Some(c),
        }
    }
}

/// SHA-256 of a dedupe key, base64url: keys contain the code, so only their hash is kept.
pub fn dedupe_hash(key: &str) -> String {
    crate::b64::encode_url(&Sha256::digest(key.as_bytes()))
}

/// Codes in memory, in the order they were added.
#[derive(Clone, Debug, Default)]
pub struct CodeStore {
    codes: Vec<Code>,
    /// Hashed dedupe key and its expiry, oldest first. Expires together with the code, so nothing about a code
    /// outlives its 10 minutes.
    seen: Vec<(String, i64)>,
}

impl CodeStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a code with the id `id` (the companion uses a random UUID). Returns the stored code, or `None` for a
    /// duplicate of a message seen in the last 10 minutes or a message older than 10 minutes.
    pub fn add(&mut self, entry: NewCode, id: String, now: i64) -> Option<Code> {
        self.prune(now);
        let key = match &entry.dedupe_key {
            Some(k) if !k.is_empty() => dedupe_hash(k),
            _ => dedupe_hash(&format!(
                "{}|{}|{}",
                entry.source.as_str(),
                entry.code,
                entry.from
            )),
        };
        if self.seen.iter().any(|(k, _)| *k == key) {
            return None;
        }

        // A timestamp from the future (wrong phone clock) must not stretch the 10 minutes
        let received_at = match entry.received_at {
            Some(t) if t != 0 => t.min(now),
            _ => now,
        };
        if now - received_at >= TTL_MS {
            return None; // too old
        }

        let expires_at = received_at + TTL_MS;
        self.seen.push((key, expires_at));
        if self.seen.len() > 2000 {
            self.seen.drain(..self.seen.len() - 1000);
        }

        let item = Code {
            id,
            code: entry.code,
            source: entry.source,
            from: entry.from,
            service_id: entry.service_id,
            service_name: entry.service_name,
            domains: entry.domains,
            auto_submit: entry.auto_submit,
            finance: entry.finance,
            confidence: entry.confidence,
            received_at,
            added_at: now,
            expires_at,
            used: false,
            used_at: None,
            spam: None,
            verified: None,
            preview: None,
        };
        self.codes.push(item.clone());
        Some(item)
    }

    /// Marks a code as used. Idempotent: only the first call sets `used_at` ([`MarkUsed::Newly`]). A used code
    /// still expires at `expires_at` like any other.
    pub fn mark_used(&mut self, id: &str, now: i64) -> MarkUsed {
        self.prune(now);
        match self.codes.iter_mut().find(|c| c.id == id) {
            None => MarkUsed::Unknown,
            Some(c) if c.used => MarkUsed::Already(c.clone()),
            Some(c) => {
                c.used = true;
                c.used_at = Some(now);
                MarkUsed::Newly(c.clone())
            }
        }
    }

    /// The live codes, newest `received_at` first (stable for equal times: in the order they were added).
    pub fn recent(&mut self, now: i64) -> Vec<Code> {
        self.prune(now);
        let mut out = self.codes.clone();
        out.sort_by_key(|c| std::cmp::Reverse(c.received_at));
        out
    }

    /// Drops expired codes and dedupe keys.
    pub fn prune(&mut self, now: i64) {
        self.codes.retain(|c| c.expires_at > now);
        self.seen.retain(|(_, exp)| *exp > now);
    }

    /// A live code by id (without pruning).
    pub fn get(&self, id: &str) -> Option<&Code> {
        self.codes.iter().find(|c| c.id == id)
    }

    /// Number of codes held (expired ones included until the next prune).
    pub fn len(&self) -> usize {
        self.codes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.codes.is_empty()
    }

    /// Number of dedupe keys held.
    pub fn seen_len(&self) -> usize {
        self.seen.len()
    }

    /// The hashed dedupe keys (for tests: they must not contain codes).
    pub fn seen_keys(&self) -> impl Iterator<Item = &str> {
        self.seen.iter().map(|(k, _)| k.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: i64 = 1_800_000_000_000;

    fn entry() -> NewCode {
        NewCode {
            code: "482913".into(),
            source: Source::Sms,
            from: "Microsoft".into(),
            service_id: None,
            service_name: None,
            domains: vec!["live.com".into()],
            auto_submit: false,
            finance: false,
            confidence: 1.0,
            received_at: None,
            dedupe_key: None,
        }
    }

    struct Ids(u32);
    impl Ids {
        fn next(&mut self) -> String {
            self.0 += 1;
            format!("id-{}", self.0)
        }
    }

    #[test]
    fn ttl_is_10_minutes() {
        assert_eq!(TTL_MS, 10 * 60 * 1000);
    }

    #[test]
    fn a_code_is_gone_exactly_10_minutes_after_it_was_received() {
        let mut s = CodeStore::new();
        let item = s
            .add(
                NewCode {
                    received_at: Some(T0),
                    ..entry()
                },
                "a".into(),
                T0,
            )
            .unwrap();
        assert_eq!(item.expires_at, T0 + TTL_MS);
        assert_eq!(s.recent(T0 + TTL_MS - 1).len(), 1);
        assert_eq!(s.recent(T0 + TTL_MS).len(), 0);
    }

    #[test]
    fn nothing_about_an_expired_code_stays_in_memory() {
        let mut s = CodeStore::new();
        s.add(
            NewCode {
                code: "918273".into(),
                dedupe_key: Some("sms|msg-1".into()),
                ..entry()
            },
            "a".into(),
            T0,
        );
        s.prune(T0 + TTL_MS);
        assert_eq!(s.len(), 0);
        assert_eq!(s.seen_len(), 0);
    }

    #[test]
    fn dedupe_keys_do_not_hold_the_code_in_clear_text() {
        let mut s = CodeStore::new();
        s.add(
            NewCode {
                code: "918273".into(),
                ..entry()
            },
            "a".into(),
            T0,
        );
        assert_eq!(s.seen_len(), 1);
        for k in s.seen_keys() {
            assert!(!k.contains("918273"));
            assert_eq!(k.len(), 43); // 32 bytes, base64url without padding
        }
        assert_eq!(
            dedupe_hash(""),
            "47DEQpj8HBSa-_TImW-5JCeuQeRkm5NMpJWZG3hSuFU"
        );
    }

    #[test]
    fn a_message_older_than_10_minutes_is_not_stored() {
        let mut s = CodeStore::new();
        assert!(
            s.add(
                NewCode {
                    received_at: Some(T0 - TTL_MS),
                    ..entry()
                },
                "a".into(),
                T0
            )
            .is_none()
        );
        assert!(s.recent(T0).is_empty());
    }

    #[test]
    fn a_timestamp_from_the_future_does_not_extend_the_lifetime() {
        let mut s = CodeStore::new();
        let item = s
            .add(
                NewCode {
                    received_at: Some(T0 + 3_600_000),
                    ..entry()
                },
                "a".into(),
                T0,
            )
            .unwrap();
        assert_eq!(item.expires_at, T0 + TTL_MS);
        assert!(s.recent(T0 + TTL_MS).is_empty());
    }

    #[test]
    fn the_same_message_is_only_stored_once_while_it_is_valid() {
        let mut s = CodeStore::new();
        assert!(
            s.add(
                NewCode {
                    dedupe_key: Some("gmail|42".into()),
                    ..entry()
                },
                "a".into(),
                T0
            )
            .is_some()
        );
        assert!(
            s.add(
                NewCode {
                    dedupe_key: Some("gmail|42".into()),
                    ..entry()
                },
                "b".into(),
                T0
            )
            .is_none()
        );
        // Without a key: source, code and sender
        assert!(s.add(entry(), "c".into(), T0).is_some());
        assert!(s.add(entry(), "d".into(), T0 + 1).is_none());
        // Once the first one expired, the same message is new again
        assert!(
            s.add(
                NewCode {
                    dedupe_key: Some("gmail|42".into()),
                    ..entry()
                },
                "e".into(),
                T0 + TTL_MS
            )
            .is_some()
        );
    }

    #[test]
    fn mark_used_with_the_injected_clock() {
        let mut s = CodeStore::new();
        let item = s.add(entry(), "a".into(), T0).unwrap();
        assert!(!item.used);
        assert_eq!(item.used_at, None);
        assert_eq!(item.added_at, T0);
        match s.mark_used("a", T0 + 1000) {
            MarkUsed::Newly(c) => assert_eq!((c.used, c.used_at), (true, Some(T0 + 1000))),
            other => panic!("{other:?}"),
        }
        match s.mark_used("a", T0 + 2000) {
            MarkUsed::Already(c) => assert_eq!(c.used_at, Some(T0 + 1000)),
            other => panic!("{other:?}"),
        }
        assert_eq!(s.mark_used("a", T0 + TTL_MS), MarkUsed::Unknown);
    }

    #[test]
    fn unknown_ids_are_not_marked() {
        let mut s = CodeStore::new();
        s.add(entry(), "a".into(), T0);
        assert_eq!(s.mark_used("nope", T0), MarkUsed::Unknown);
        assert_eq!(s.mark_used("", T0), MarkUsed::Unknown);
        assert!(!s.get("a").unwrap().used);
    }

    #[test]
    fn a_used_code_still_expires_10_minutes_after_it_was_received() {
        let mut s = CodeStore::new();
        let item = s
            .add(
                NewCode {
                    received_at: Some(T0),
                    ..entry()
                },
                "a".into(),
                T0,
            )
            .unwrap();
        s.mark_used("a", T0 + 60_000);
        assert!(s.recent(T0 + 60_000)[0].used);
        assert_eq!(s.recent(item.received_at + TTL_MS - 1).len(), 1);
        assert!(s.recent(item.received_at + TTL_MS).is_empty());
        assert_eq!(s.len(), 0);
        assert_eq!(
            s.mark_used("a", item.received_at + TTL_MS),
            MarkUsed::Unknown
        );
    }

    #[test]
    fn recent_is_newest_first_and_dedupe_keys_are_capped() {
        let mut s = CodeStore::new();
        let mut ids = Ids(0);
        for i in 0..2500i64 {
            let e = NewCode {
                code: format!("{}", 100_000 + i),
                received_at: Some(T0 + i),
                dedupe_key: Some(format!("sms|{i}")),
                ..entry()
            };
            s.add(e, ids.next(), T0 + 2500);
        }
        assert!(s.seen_len() <= 2000);
        let r = s.recent(T0 + 2500);
        assert_eq!(r.len(), 2500);
        assert_eq!(r[0].received_at, T0 + 2499);
        assert_eq!(r[2499].received_at, T0);
    }

    /// Port of "nothing is written to disk": the store only keeps codes in memory, so its code (the part above the
    /// tests) uses no file or other I/O API at all.
    #[test]
    fn nothing_is_written_to_disk() {
        let src = include_str!("store.rs");
        let code = src.split("#[cfg(test)]").next().unwrap();
        for api in [
            "std::fs",
            "std::io",
            "std::net",
            "File::",
            "OpenOptions",
            "tokio",
        ] {
            assert!(!code.contains(api), "store.rs uses {api}");
        }
    }

    #[test]
    fn json_matches_the_companion() {
        let mut s = CodeStore::new();
        let item = s
            .add(
                NewCode {
                    received_at: Some(T0),
                    ..entry()
                },
                "a".into(),
                T0,
            )
            .unwrap();
        let v = serde_json::to_value(&item).unwrap();
        let keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        let mut expected = vec![
            "id",
            "code",
            "source",
            "from",
            "serviceId",
            "serviceName",
            "domains",
            "autoSubmit",
            "finance",
            "confidence",
            "receivedAt",
            "addedAt",
            "expiresAt",
            "used",
            "usedAt",
        ];
        let mut got = keys.clone();
        got.sort_unstable();
        expected.sort_unstable();
        assert_eq!(got, expected);
        assert_eq!(v["source"], "sms");
        assert!(v["usedAt"].is_null());
        let back: Code = serde_json::from_value(v).unwrap();
        assert_eq!(back, item);
    }
}
