//! The in-memory code store shared by the server and the sources, with change events.
//!
//! The rules (10-minute lifetime, dedupe, used state) are codehop-core's; this wrapper adds the lock, the clock,
//! random ids and the events that the WebSocket and the long poll wait for.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::sync::broadcast;

pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

pub fn system_clock() -> Clock {
    Arc::new(crate::util::now_ms)
}

pub const TTL_MS: i64 = 10 * 60 * 1000;

/// What a source hands to the store. Only these fields are kept: never a subject or message text.
#[derive(Clone, Debug, Default)]
pub struct NewCode {
    pub code: String,
    pub source: String,
    pub from: String,
    pub service_id: Option<String>,
    pub service_name: Option<String>,
    pub domains: Vec<String>,
    pub auto_submit: bool,
    pub finance: bool,
    pub confidence: f64,
    pub received_at: Option<i64>,
    pub dedupe_key: Option<String>,
}

/// A stored code.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    pub code: String,
    pub source: String,
    pub from: String,
    pub service_id: Option<String>,
    pub service_name: Option<String>,
    pub domains: Vec<String>,
    pub auto_submit: bool,
    pub finance: bool,
    pub confidence: f64,
    pub received_at: i64,
    /// When the code reached the store; `received_at` is the provider's time and can be seconds older.
    pub added_at: i64,
    pub expires_at: i64,
    pub used: bool,
    pub used_at: Option<i64>,
}

/// A number as JavaScript's JSON.stringify prints it (no ".0" on whole numbers).
pub fn js_number(f: f64) -> Value {
    if f.is_finite() && f.fract() == 0.0 && f.abs() < 9.0e15 {
        json!(f as i64)
    } else if f.is_finite() {
        json!(f)
    } else {
        Value::Null
    }
}

impl Item {
    /// What clients see of a code (publicCode() in server.js). No message text.
    pub fn public_json(&self) -> Value {
        json!({
            "id": self.id,
            "code": self.code,
            "source": self.source,
            "from": self.from,
            "serviceId": self.service_id,
            "serviceName": self.service_name,
            "domains": self.domains,
            "autoSubmit": self.auto_submit,
            "finance": self.finance,
            "confidence": js_number(self.confidence),
            "receivedAt": self.received_at,
            "expiresAt": self.expires_at,
            "used": self.used,
        })
    }

    /// Every field the store keeps (tests check that nothing else is kept).
    pub fn field_names() -> [&'static str; 15] {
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
            "usedAt",
        ]
    }
}

#[derive(Clone, Debug)]
pub enum StoreEvent {
    Code(Item),
    Used(Item),
}

// TODO(core): replace with codehop_core::store once its API is settled (core-requests.md, item 4).
mod rules {
    use std::collections::HashMap;

    use super::{Item, NewCode, TTL_MS};

    #[derive(Default)]
    pub struct Rules {
        codes: Vec<Item>,
        /// hashed dedupe key -> expiresAt
        seen: HashMap<String, i64>,
    }

    impl Rules {
        pub fn prune(&mut self, now: i64) {
            self.codes.retain(|c| c.expires_at > now);
            self.seen.retain(|_, exp| *exp > now);
        }

        pub fn add(&mut self, e: NewCode, now: i64, id: String) -> Option<Item> {
            self.prune(now);
            let raw = e
                .dedupe_key
                .clone()
                .unwrap_or_else(|| format!("{}|{}|{}", e.source, e.code, e.from));
            let key = crate::util::base64url(&crate::util::sha256(raw.as_bytes()));
            if self.seen.contains_key(&key) {
                return None;
            }
            let received_at = e.received_at.filter(|r| *r != 0).unwrap_or(now).min(now);
            if now - received_at >= TTL_MS {
                return None;
            }
            let expires_at = received_at + TTL_MS;
            self.seen.insert(key, expires_at);
            let item = Item {
                id,
                code: e.code,
                source: e.source,
                from: e.from,
                service_id: e.service_id,
                service_name: e.service_name,
                domains: e.domains,
                auto_submit: e.auto_submit,
                finance: e.finance,
                confidence: e.confidence,
                received_at,
                added_at: now,
                expires_at,
                used: false,
                used_at: None,
            };
            self.codes.push(item.clone());
            Some(item)
        }

        pub fn mark_used(&mut self, id: &str, now: i64) -> Option<(Item, bool)> {
            self.prune(now);
            let c = self.codes.iter_mut().find(|c| c.id == id)?;
            let first = !c.used;
            if first {
                c.used = true;
                c.used_at = Some(now);
            }
            Some((c.clone(), first))
        }

        pub fn recent(&mut self, now: i64) -> Vec<Item> {
            self.prune(now);
            let mut v = self.codes.clone();
            v.sort_by_key(|c| std::cmp::Reverse(c.received_at));
            v
        }
    }
}

/// The store with its lock, clock and events.
pub struct CodeStore {
    rules: Mutex<rules::Rules>,
    events: broadcast::Sender<StoreEvent>,
    clock: Clock,
}

impl Default for CodeStore {
    fn default() -> Self {
        CodeStore::new(system_clock())
    }
}

impl CodeStore {
    pub fn new(clock: Clock) -> CodeStore {
        CodeStore {
            rules: Mutex::new(rules::Rules::default()),
            events: broadcast::channel(256).0,
            clock,
        }
    }

    pub fn now(&self) -> i64 {
        (self.clock)()
    }

    /// Adds a code; None for a duplicate or a code older than 10 minutes. Emits [`StoreEvent::Code`].
    pub fn add(&self, entry: NewCode) -> Option<Item> {
        let now = self.now();
        let item = self
            .rules
            .lock()
            .unwrap()
            .add(entry, now, crate::util::random_uuid())?;
        let _ = self.events.send(StoreEvent::Code(item.clone()));
        Some(item)
    }

    /// Marks a code used. Idempotent: only the first call emits [`StoreEvent::Used`]. None for unknown or expired ids.
    pub fn mark_used(&self, id: &str) -> Option<Item> {
        let now = self.now();
        let (item, first) = self.rules.lock().unwrap().mark_used(id, now)?;
        if first {
            let _ = self.events.send(StoreEvent::Used(item.clone()));
        }
        Some(item)
    }

    /// Unexpired codes, newest first.
    pub fn recent(&self) -> Vec<Item> {
        let now = self.now();
        self.rules.lock().unwrap().recent(now)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<StoreEvent> {
        self.events.subscribe()
    }
}
