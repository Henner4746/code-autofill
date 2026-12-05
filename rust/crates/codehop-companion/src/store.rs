//! The in-memory code store shared by the server and the sources, with change events.
//!
//! The rules (10-minute lifetime, dedupe, used state) are codehop-core's [`codehop_core::CodeStore`]; this wrapper
//! adds the lock, the clock, random ids and the events that the WebSocket and the long poll wait for.

use std::sync::{Arc, Mutex};

use codehop_core::store::MarkUsed;
use serde_json::{Value, json};
use tokio::sync::broadcast;

pub use codehop_core::store::{NewCode, TTL_MS};

/// A stored code.
pub type Item = codehop_core::Code;

pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

pub fn system_clock() -> Clock {
    Arc::new(crate::util::now_ms)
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

/// What clients see of a code (publicCode() in server.js). No message text.
pub fn public_json(c: &Item) -> Value {
    json!({
        "id": c.id,
        "code": c.code,
        "source": c.source.as_str(),
        "from": c.from,
        "serviceId": c.service_id,
        "serviceName": c.service_name,
        "domains": c.domains,
        "autoSubmit": c.auto_submit,
        "finance": c.finance,
        "confidence": js_number(c.confidence),
        "receivedAt": c.received_at,
        "expiresAt": c.expires_at,
        "used": c.used,
    })
}

#[derive(Clone, Debug)]
pub enum StoreEvent {
    Code(Item),
    Used(Item),
}

/// The store with its lock, clock and events.
pub struct CodeStore {
    inner: Mutex<codehop_core::CodeStore>,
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
            inner: Mutex::new(codehop_core::CodeStore::new()),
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
            .inner
            .lock()
            .unwrap()
            .add(entry, crate::util::random_uuid(), now)?;
        let _ = self.events.send(StoreEvent::Code(item.clone()));
        Some(item)
    }

    /// Marks a code used. Idempotent: only the first call emits [`StoreEvent::Used`]. None for unknown or expired ids.
    pub fn mark_used(&self, id: &str) -> Option<Item> {
        let now = self.now();
        let r = self.inner.lock().unwrap().mark_used(id, now);
        match r {
            MarkUsed::Unknown => None,
            MarkUsed::Already(c) => Some(c),
            MarkUsed::Newly(c) => {
                let _ = self.events.send(StoreEvent::Used(c.clone()));
                Some(c)
            }
        }
    }

    /// Unexpired codes, newest first.
    pub fn recent(&self) -> Vec<Item> {
        let now = self.now();
        self.inner.lock().unwrap().recent(now)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<StoreEvent> {
        self.events.subscribe()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codehop_core::Source;

    fn entry(code: &str, key: &str) -> NewCode {
        NewCode {
            code: code.into(),
            source: Source::Sms,
            from: "Microsoft".into(),
            service_id: None,
            service_name: None,
            domains: vec![],
            auto_submit: false,
            finance: false,
            confidence: 1.0,
            received_at: None,
            dedupe_key: Some(key.into()),
        }
    }

    #[tokio::test]
    async fn events_once_per_change() {
        let s = CodeStore::default();
        let mut rx = s.subscribe();
        let item = s.add(entry("482913", "a")).unwrap();
        assert!(s.add(entry("482913", "a")).is_none(), "duplicate");
        assert!(matches!(rx.recv().await.unwrap(), StoreEvent::Code(c) if c.id == item.id));
        assert!(s.mark_used(&item.id).unwrap().used);
        assert!(s.mark_used(&item.id).unwrap().used);
        assert!(matches!(rx.recv().await.unwrap(), StoreEvent::Used(c) if c.id == item.id));
        assert!(rx.try_recv().is_err(), "no second used event");
        assert!(s.mark_used("nope").is_none());
        assert!(s.mark_used("").is_none());
        assert!(rx.try_recv().is_err(), "unknown ids emit nothing");
        assert_eq!(public_json(&item)["confidence"].to_string(), "1");
        assert_eq!(public_json(&item)["source"], "sms");
    }

    /// Port of "markUsed and events work with the injected clock" and "a used code still expires 10 minutes after
    /// it was received", through this wrapper's clock.
    #[tokio::test]
    async fn the_injected_clock_decides_expiry() {
        use std::sync::atomic::{AtomicI64, Ordering};
        let t = Arc::new(AtomicI64::new(1_800_000_000_000));
        let c = t.clone();
        let s = CodeStore::new(Arc::new(move || c.load(Ordering::SeqCst)));
        let mut rx = s.subscribe();
        let item = s.add(entry("482913", "a")).unwrap();
        assert_eq!(item.expires_at, item.received_at + TTL_MS);
        t.fetch_add(60_000, Ordering::SeqCst);
        assert!(s.mark_used(&item.id).unwrap().used);
        assert!(s.recent()[0].used);
        t.store(item.received_at + TTL_MS - 1, Ordering::SeqCst);
        assert_eq!(s.recent().len(), 1);
        t.fetch_add(1, Ordering::SeqCst);
        assert!(s.recent().is_empty());
        assert!(s.mark_used(&item.id).is_none());
        let events: Vec<&str> = std::iter::from_fn(|| rx.try_recv().ok())
            .map(|e| match e {
                StoreEvent::Code(_) => "code",
                StoreEvent::Used(_) => "used",
            })
            .collect();
        assert_eq!(events, ["code", "used"]);
    }

    /// Port of "nothing is written to disk" for this wrapper (the rules are checked in codehop-core).
    #[test]
    fn nothing_is_written_to_disk() {
        let src = include_str!("store.rs");
        let code = src.split("#[cfg(test)]").next().unwrap();
        for api in ["std::fs", "std::io", "tokio::fs", "File::", "OpenOptions"] {
            assert!(!code.contains(api), "store.rs uses {api}");
        }
    }
}
