//! Sliding-window rate limit per key: at most `limit` hits in any `window_ms`. Keys are SHA-256 hashes, so no token
//! is kept here in clear text.

use std::collections::{HashMap, VecDeque};

use crate::store::Clock;

pub struct RateLimiter {
    limit: usize,
    window_ms: i64,
    now: Clock,
    /// hashed key -> hit times, oldest first
    hits: HashMap<String, VecDeque<i64>>,
}

/// The outcome of one hit.
#[derive(Debug, PartialEq, Eq)]
pub enum Hit {
    Ok,
    /// Seconds until the next hit is allowed (at least 1).
    Limited(i64),
}

impl RateLimiter {
    pub fn new(limit: usize, window_ms: i64, now: Clock) -> RateLimiter {
        RateLimiter {
            limit,
            window_ms,
            now,
            hits: HashMap::new(),
        }
    }

    fn prune(&mut self, t: i64) {
        let window = self.window_ms;
        self.hits.retain(|_, times| {
            while times.front().is_some_and(|&x| x <= t - window) {
                times.pop_front();
            }
            !times.is_empty()
        });
    }

    /// Counts one hit for `key`.
    pub fn hit(&mut self, key: &str) -> Hit {
        let t = (self.now)();
        self.prune(t);
        let k = crate::util::base64url(&crate::util::sha256(key.as_bytes()));
        let times = self.hits.entry(k).or_default();
        if times.len() >= self.limit {
            let oldest = *times.front().expect("limit is at least 1");
            let ms = oldest + self.window_ms - t;
            return Hit::Limited(((ms + 999).div_euclid(1000)).max(1));
        }
        times.push_back(t);
        Hit::Ok
    }

    pub fn size(&self) -> usize {
        self.hits.len()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicI64, Ordering};

    use super::*;

    #[test]
    fn sliding_window_per_key_keys_hashed() {
        let clock = Arc::new(AtomicI64::new(0));
        let c = clock.clone();
        let mut rl = RateLimiter::new(3, 1000, Arc::new(move || c.load(Ordering::SeqCst)));
        for _ in 0..3 {
            assert_eq!(rl.hit("token-a"), Hit::Ok);
        }
        assert_eq!(rl.hit("token-a"), Hit::Limited(1));
        assert_eq!(
            rl.hit("token-b"),
            Hit::Ok,
            "another token has its own budget"
        );
        clock.store(500, Ordering::SeqCst);
        assert_ne!(rl.hit("token-a"), Hit::Ok);
        clock.store(1000, Ordering::SeqCst);
        assert_eq!(rl.hit("token-a"), Hit::Ok);
        clock.store(5000, Ordering::SeqCst);
        rl.hit("token-c");
        assert_eq!(rl.size(), 1, "idle keys are forgotten");
        assert!(!rl.hits.keys().any(|k| k.contains("token")));
    }
}
