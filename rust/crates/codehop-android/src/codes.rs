//! The app's list of received codes (in memory only) and its rules: one entry per code even when it arrives by
//! two routes, the link between an SMS found here and the same code coming back from the PC, used state, expiry,
//! and which codes the keyboard strip and the tile may offer.
//!
//! The list never shows anything itself: Kotlin's `CodeRepo` asks it and then posts the notification, sets the
//! clipboard and tells the screen.

use std::collections::VecDeque;
use std::sync::Mutex;

use crate::{Code, lock};

/// The same code by two routes (e.g. SMS here and from the PC) within this time is kept once.
pub const TWIN_WINDOW_MS: i64 = 120_000;

/// Codes younger than this are offered by the keyboard strip and the Quick Settings tile.
pub const FRESH_MS: i64 = 3 * 60_000;

/// PC ids reported as used by this phone that are remembered (see [`CodeBook::reported`]).
const REPORTED_MAX: usize = 50;

#[derive(Debug, Default)]
struct State {
    /// In arrival order, as Kotlin's LinkedHashMap was: the first twin found is the oldest.
    codes: Vec<Code>,
    /// PC ids this phone reported as used; their echo from the PC must not clear the clip the user just made.
    reported: VecDeque<String>,
}

/// A code marked used because another device (or this one, echoed back by the PC) used it.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct UsedCode {
    pub code: Code,
    /// This phone reported it itself: the clipboard is left alone.
    pub self_reported: bool,
}

/// The codes of this process.
#[derive(Debug, Default, uniffi::Object)]
pub struct CodeBook {
    state: Mutex<State>,
}

#[uniffi::export]
impl CodeBook {
    #[uniffi::constructor]
    pub fn new() -> Self {
        CodeBook::default()
    }

    /// Adds a new code. Returns true when it was stored and the caller shows it (notification, clipboard, screen);
    /// false for a code already known by id, a twin, an expired or an already used one.
    ///
    /// A twin is the same code within [`TWIN_WINDOW_MS`] of a known one: when an SMS found here comes back from
    /// the PC, the PC's id is remembered, so "used" works in both directions.
    pub fn add(&self, code: Code, now: i64) -> bool {
        let mut s = lock(&self.state);
        if s.codes.iter().any(|c| c.id == code.id) {
            return false;
        }
        if let Some(twin) = s.codes.iter_mut().find(|c| {
            c.code == code.code && (c.received_at - code.received_at).abs() < TWIN_WINDOW_MS
        }) {
            if twin.pc_id.is_none() && code.pc_id.is_some() && !twin.test {
                twin.pc_id = code.pc_id;
                twin.used = twin.used || code.used;
            }
            return false;
        }
        if code.expires_at < now || code.used {
            return false;
        }
        s.codes.push(code);
        true
    }

    /// Codes that have not expired, newest first. Expired ones are dropped.
    pub fn recent(&self, now: i64) -> Vec<Code> {
        let mut s = lock(&self.state);
        s.codes.retain(|c| c.expires_at >= now);
        let mut list = s.codes.clone();
        // Stable, as Kotlin's sortedByDescending: codes received in the same millisecond keep arrival order
        list.sort_by_key(|c| std::cmp::Reverse(c.received_at));
        list
    }

    /// The code with this id, unless it expired.
    pub fn get(&self, id: String, now: i64) -> Option<Code> {
        lock(&self.state)
            .codes
            .iter()
            .find(|c| c.id == id && c.expires_at >= now)
            .cloned()
    }

    /// Codes for the keyboard strip and the Quick Settings tile: younger than 3 minutes, not used yet, and only
    /// trusted, non-finance ones (spam, unverified and bank/TAN codes are never suggested without a tap).
    pub fn fresh(&self, now: i64) -> Vec<Code> {
        self.recent(now)
            .into_iter()
            .filter(|c| now - c.received_at < FRESH_MS && !c.used && c.offered_directly)
            .collect()
    }

    /// Removes every test code and returns their ids (their notifications are cancelled), so "Send test code" can
    /// be used again right away.
    pub fn remove_tests(&self) -> Vec<String> {
        let mut s = lock(&self.state);
        let ids = s
            .codes
            .iter()
            .filter(|c| c.test)
            .map(|c| c.id.clone())
            .collect();
        s.codes.retain(|c| !c.test);
        ids
    }

    /// Another device (or this one, echoed back) used the code with the PC id `pc_id`: it is greyed out. Returns
    /// the updated code, or `None` for an unknown id or a code already used.
    pub fn mark_used(&self, pc_id: String) -> Option<UsedCode> {
        let mut s = lock(&self.state);
        let c = s
            .codes
            .iter_mut()
            .find(|c| c.pc_id.as_deref() == Some(pc_id.as_str()) && !c.used)?;
        c.used = true;
        let code = c.clone();
        let self_reported = match s.reported.iter().position(|x| *x == pc_id) {
            Some(i) => {
                s.reported.remove(i);
                true
            }
            None => false,
        };
        Some(UsedCode {
            code,
            self_reported,
        })
    }

    /// Whether the user's copy of `code` is to be reported to the paired PC: it knows the code, and it is neither a
    /// test code nor already used. If so the PC id is remembered (see [`CodeBook::mark_used`]) and returned.
    pub fn report_copy(&self, code: Code) -> Option<String> {
        let pc_id = code.pc_id?;
        if code.test || code.used {
            return None;
        }
        let mut s = lock(&self.state);
        if !s.reported.contains(&pc_id) {
            s.reported.push_back(pc_id.clone());
        }
        while s.reported.len() > REPORTED_MAX {
            s.reported.pop_front();
        }
        Some(pc_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Trust, test_code};

    const T0: i64 = 1_800_000_000_000;

    fn code(id: &str, value: &str, at: i64) -> Code {
        Code::new(
            id.into(),
            value.into(),
            "sms",
            Some("GitHub".into()),
            "GitHub".into(),
            at,
            at + crate::CODE_TTL_MS,
            Trust::Trusted,
            false,
        )
    }

    fn from_pc(id: &str, value: &str, at: i64) -> Code {
        let mut c = code(&format!("pc-{id}"), value, at);
        c.pc_id = Some(id.into());
        c
    }

    #[test]
    fn a_code_is_kept_once_by_id() {
        let book = CodeBook::new();
        assert!(book.add(code("a", "123456", T0), T0));
        assert!(!book.add(code("a", "654321", T0), T0));
        assert_eq!(book.recent(T0).len(), 1);
    }

    #[test]
    fn the_same_code_by_two_routes_within_two_minutes_is_kept_once_and_linked_to_the_pc() {
        let book = CodeBook::new();
        assert!(book.add(code("sms-1", "482913", T0), T0));
        // The forwarded SMS comes back from the PC with its id
        assert!(!book.add(from_pc("p1", "482913", T0 + 5_000), T0 + 6_000));
        let list = book.recent(T0 + 6_000);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "sms-1");
        assert_eq!(list[0].pc_id.as_deref(), Some("p1"));
        // Used on the PC: the phone's entry is greyed out
        let used = book.mark_used("p1".into()).unwrap();
        assert_eq!(used.code.id, "sms-1");
        assert!(used.code.used);
        assert!(!used.self_reported);
        assert_eq!(book.mark_used("p1".into()), None, "already used");
        // Two minutes apart it is a new code
        assert!(book.add(
            code("sms-2", "482913", T0 + TWIN_WINDOW_MS),
            T0 + TWIN_WINDOW_MS
        ));
    }

    #[test]
    fn a_twin_never_links_a_test_code_and_keeps_its_used_state() {
        let book = CodeBook::new();
        let t = test_code("Codehop".into(), T0);
        assert!(book.add(t.clone(), T0));
        assert!(!book.add(from_pc("p", "000000", T0), T0));
        assert_eq!(book.get(t.id.clone(), T0).unwrap().pc_id, None);

        let book = CodeBook::new();
        assert!(book.add(code("s", "111222", T0), T0));
        let mut used = from_pc("q", "111222", T0);
        used.used = true;
        assert!(!book.add(used, T0));
        assert!(book.get("s".into(), T0).unwrap().used);
    }

    #[test]
    fn expired_and_used_codes_are_not_added() {
        let book = CodeBook::new();
        assert!(!book.add(code("old", "123456", T0 - crate::CODE_TTL_MS - 1), T0));
        let mut used = from_pc("u", "654321", T0);
        used.used = true;
        assert!(!book.add(used, T0));
        assert!(book.recent(T0).is_empty());
    }

    #[test]
    fn recent_is_newest_first_and_drops_expired_codes() {
        let book = CodeBook::new();
        book.add(code("a", "111111", T0), T0);
        book.add(code("b", "222222", T0 + 1_000), T0);
        book.add(code("c", "333333", T0 + 500), T0);
        let ids: Vec<_> = book.recent(T0 + 2_000).into_iter().map(|c| c.id).collect();
        assert_eq!(ids, ["b", "c", "a"]);
        assert_eq!(book.get("a".into(), T0 + crate::CODE_TTL_MS + 1), None);
        let ids: Vec<_> = book
            .recent(T0 + crate::CODE_TTL_MS + 600)
            .into_iter()
            .map(|c| c.id)
            .collect();
        assert_eq!(ids, ["b"]);
    }

    #[test]
    fn fresh_codes_are_young_unused_and_offered_directly() {
        let book = CodeBook::new();
        book.add(code("ok", "111111", T0), T0);
        let mut bank = code("bank", "222222", T0);
        bank = Code::new(
            bank.id,
            bank.code,
            "sms",
            None,
            bank.from,
            T0,
            bank.expires_at,
            Trust::Trusted,
            true,
        );
        book.add(bank, T0);
        let spam = Code::new(
            "spam".into(),
            "333333".into(),
            "gmail",
            None,
            "x@y.z".into(),
            T0,
            T0 + crate::CODE_TTL_MS,
            Trust::Spam,
            false,
        );
        book.add(spam, T0);
        let ids: Vec<_> = book.fresh(T0 + 1_000).into_iter().map(|c| c.id).collect();
        assert_eq!(ids, ["ok"]);
        assert!(book.fresh(T0 + FRESH_MS).is_empty(), "three minutes old");
    }

    #[test]
    fn test_codes_are_replaced_and_never_reported() {
        let book = CodeBook::new();
        let t = test_code("Codehop".into(), T0);
        assert!(t.test && t.offered_directly && t.code == "000000");
        book.add(t.clone(), T0);
        book.add(code("real", "123456", T0), T0);
        assert_eq!(book.remove_tests(), vec![t.id.clone()]);
        assert_eq!(book.recent(T0).len(), 1);
        assert_eq!(book.report_copy(t), None);
    }

    #[test]
    fn an_echo_of_a_reported_copy_leaves_the_clipboard_alone() {
        let book = CodeBook::new();
        let c = from_pc("p9", "987654", T0);
        book.add(c.clone(), T0);
        assert_eq!(book.report_copy(c), Some("p9".into()));
        let used = book.mark_used("p9".into()).unwrap();
        assert!(used.self_reported);
        // Only codes the PC knows are reported
        assert_eq!(book.report_copy(code("local", "1234", T0)), None);
    }

    #[test]
    fn at_most_fifty_reported_ids_are_remembered() {
        let book = CodeBook::new();
        for i in 0..60 {
            book.report_copy(from_pc(&format!("r{i}"), "1", T0));
        }
        let s = lock(&book.state);
        assert_eq!(s.reported.len(), REPORTED_MAX);
        assert_eq!(s.reported.front().map(String::as_str), Some("r10"));
    }
}
