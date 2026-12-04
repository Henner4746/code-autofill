//! What the background work writes to the settings, and when.
//!
//! Per-poll bookkeeping is kept in memory and written to SharedPreferences only when it matters: every write wakes
//! the SharedPreferences writer thread, and the PC long poll ends every 45 s, the mail poll every 3 s during a
//! burst. Also the time budget of the SMS receiver.

use std::sync::Mutex;

use crate::lock;

/// A value that only moved forward in time is written at most this often.
pub const MAX_AGE_MS: i64 = 5 * 60_000;

/// How far before the stored mail cursor a mail search starts, so nothing at the edge is missed.
pub const MAIL_OVERLAP_MS: i64 = 60_000;

/// The PC counts as connected for this long after its last answer (a long poll ends every 45 s).
pub const CONNECTED_MS: i64 = 90_000;

/// Whether a time stamp must be written now. `written_at` is the value last written (0 = never); `changed`:
/// something a restart must not lose happened (the PC link came back, new mail was read).
pub fn due(now: i64, written_at: i64, changed: bool) -> bool {
    changed || written_at <= 0 || now < written_at || now - written_at >= MAX_AGE_MS
}

/// Whether the mail cursor must be written now. Besides [`due`]: once more as soon as the search overlap has passed
/// since the last poll that read new mail. Otherwise a restart within [`MAX_AGE_MS`] would search from a cursor
/// that still covers that mail and offer its codes again (the list of mails already read is kept in memory only).
/// `last_mail_at`: the last poll that read new mail, 0 if none.
pub fn mail_cursor_due(now: i64, written_at: i64, read_mail: bool, last_mail_at: i64) -> bool {
    due(now, written_at, read_mail)
        || (last_mail_at > 0
            && written_at < last_mail_at + MAIL_OVERLAP_MS
            && now >= last_mail_at + MAIL_OVERLAP_MS)
}

/// Whether the main screen shows the PC as connected at `now`, leaving errors aside.
#[uniffi::export]
pub fn pc_connected(last_sync: i64, now: i64) -> bool {
    last_sync > 0 && now - last_sync < CONNECTED_MS
}

/// [`CONNECTED_MS`] for Kotlin: until when a PC that answered at `last_sync` counts as connected.
#[uniffi::export]
pub fn pc_connected_until(last_sync: i64) -> i64 {
    last_sync + CONNECTED_MS
}

/// What to write to the settings: `None` fields stay as they are.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LinkWrite {
    pub last_sync: Option<i64>,
    pub last_error: Option<String>,
}

#[derive(Debug)]
struct LinkState {
    last_sync: i64,
    last_error: String,
    written_sync: i64,
    written_error: String,
}

/// The connection to the paired PC as the main screen shows it: time of the last answer and the last error.
/// Current in memory after every long poll; [`PcLinkBook::synced`] and [`PcLinkBook::failed`] return what has to be
/// written to the settings, or `None`. The screen calls the PC connected while the last answer is younger than
/// [`CONNECTED_MS`], so a value written up to [`MAX_AGE_MS`] ago only matters after the process was restarted, and
/// then the link has to be established again anyway.
#[derive(Debug, uniffi::Object)]
pub struct PcLinkBook {
    state: Mutex<LinkState>,
}

#[uniffi::export]
impl PcLinkBook {
    /// Starts from the values last written to the settings.
    #[uniffi::constructor]
    pub fn new(last_sync: i64, last_error: String) -> Self {
        PcLinkBook {
            state: Mutex::new(LinkState {
                last_sync,
                last_error: last_error.clone(),
                written_sync: last_sync,
                written_error: last_error,
            }),
        }
    }

    pub fn last_sync(&self) -> i64 {
        lock(&self.state).last_sync
    }

    pub fn last_error(&self) -> String {
        lock(&self.state).last_error.clone()
    }

    /// Whether the main screen shows the PC as connected at `now`, leaving errors aside.
    pub fn connected(&self, now: i64) -> bool {
        pc_connected(lock(&self.state).last_sync, now)
    }

    /// The PC answered at `now`. The link came back (or the error was cleared): written at once, otherwise at most
    /// every few minutes.
    pub fn synced(&self, now: i64) -> Option<LinkWrite> {
        let mut s = lock(&self.state);
        s.last_sync = now;
        s.last_error.clear();
        let error_cleared = !s.written_error.is_empty();
        if !due(now, s.written_sync, error_cleared) {
            return None;
        }
        s.written_sync = now;
        s.written_error.clear();
        Some(LinkWrite {
            last_sync: Some(now),
            last_error: error_cleared.then(String::new),
        })
    }

    /// The PC could not be reached, or an SMS could not be forwarded; a repeated error is not written again.
    pub fn failed(&self, error: String) -> Option<LinkWrite> {
        let mut s = lock(&self.state);
        s.last_error = error.clone();
        if error == s.written_error {
            return None;
        }
        s.written_error = error.clone();
        Some(LinkWrite {
            last_sync: None,
            last_error: Some(error),
        })
    }
}

/// Everything the SMS receiver does (finding the code, then forwarding) ends within this time after the SMS
/// arrived: the system allows a broadcast receiver about 10 s, also with `goAsync()`.
pub const SMS_TOTAL_MS: i64 = 9_000;
pub const SMS_CONNECT_MS: i64 = 3_000;
pub const SMS_READ_MS: i64 = 5_000;
/// Below this a forward is not started: it could not finish.
pub const SMS_MIN_FORWARD_MS: i64 = 1_000;

/// [`SMS_TOTAL_MS`] for Kotlin: the receiver's deadline.
#[uniffi::export]
pub fn sms_budget_ms() -> i64 {
    SMS_TOTAL_MS
}

/// Connect and read timeouts for a forward with `remaining_ms` of the budget left, or `None` to skip it.
pub fn forward_timeouts(remaining_ms: i64) -> Option<(i64, i64)> {
    if remaining_ms < SMS_MIN_FORWARD_MS {
        return None;
    }
    let connect = SMS_CONNECT_MS.min(remaining_ms / 2);
    let read = SMS_READ_MS.min(remaining_ms - connect);
    Some((connect, read))
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: i64 = 1_800_000_000_000;

    #[test]
    fn time_stamp_is_written_at_most_every_few_minutes_unless_something_changed() {
        assert!(due(T0, 0, false), "never written");
        assert!(!due(T0 + 45_000, T0, false));
        assert!(due(T0 + 45_000, T0, true));
        assert!(!due(T0 + MAX_AGE_MS - 1, T0, false));
        assert!(due(T0 + MAX_AGE_MS, T0, false));
        assert!(due(T0 - 1, T0, false), "clock went backwards");
    }

    #[test]
    fn mail_cursor_is_written_again_once_the_overlap_has_passed_after_new_mail() {
        let overlap = MAIL_OVERLAP_MS;
        // Poll at T0 reads a code mail: written at once
        assert!(mail_cursor_due(T0, T0 - 3_000, true, T0));
        // Polls every 3 s without new mail: not written while a restart's search would still start before T0 ...
        assert!(!mail_cursor_due(T0 + 30_000, T0, false, T0));
        assert!(!mail_cursor_due(T0 + overlap - 1, T0, false, T0));
        // ... then once, so a restarted search (cursor minus the overlap) no longer covers that mail
        assert!(mail_cursor_due(T0 + overlap, T0, false, T0));
        assert!(!mail_cursor_due(
            T0 + overlap + 3_000,
            T0 + overlap,
            false,
            T0
        ));
        // No mail read since the last write: the plain five-minute rule
        assert!(!mail_cursor_due(T0 + overlap, T0, false, 0));
    }

    #[test]
    fn long_polls_are_kept_in_memory_and_written_every_five_minutes() {
        let book = PcLinkBook::new(0, String::new());
        let mut writes = 0;
        // One long poll every 45 s for an hour, as with the companion holding /api/wait
        for i in 0..80 {
            let now = T0 + i * 45_000;
            let w = book.synced(now);
            assert_eq!(book.last_sync(), now, "always current in memory");
            if let Some(w) = w {
                writes += 1;
                assert_eq!(w.last_sync, Some(now));
                assert_eq!(w.last_error, None, "no error to clear");
            }
        }
        // 80 polls in 60 min: the first one and then one about every 5 minutes, instead of 80 writes
        assert_eq!(writes, 12);
    }

    #[test]
    fn error_is_written_once_and_the_returning_link_at_once() {
        let book = PcLinkBook::new(T0, String::new());
        assert_eq!(book.synced(T0 + 45_000), None);

        let down = book.failed("timeout".into());
        assert_eq!(
            down,
            Some(LinkWrite {
                last_sync: None,
                last_error: Some("timeout".into())
            })
        );
        assert_eq!(book.last_error(), "timeout");
        assert_eq!(
            book.failed("timeout".into()),
            None,
            "same error again: nothing to write"
        );
        assert_eq!(
            book.failed("refused".into()),
            Some(LinkWrite {
                last_sync: None,
                last_error: Some("refused".into())
            })
        );

        // The PC answers again 10 s later: the cleared error and the time are written together
        assert_eq!(
            book.synced(T0 + 55_000),
            Some(LinkWrite {
                last_sync: Some(T0 + 55_000),
                last_error: Some(String::new())
            })
        );
        assert_eq!(book.last_error(), "");
        assert_eq!(book.synced(T0 + 100_000), None);
    }

    #[test]
    fn starts_from_the_written_values() {
        let book = PcLinkBook::new(T0, "old".into());
        assert_eq!(book.last_sync(), T0);
        assert_eq!(book.last_error(), "old");
        assert_eq!(
            book.failed("old".into()),
            None,
            "the same error is already written"
        );
        assert_eq!(
            book.synced(T0 + 1_000),
            Some(LinkWrite {
                last_sync: Some(T0 + 1_000),
                last_error: Some(String::new())
            })
        );
    }

    #[test]
    fn pc_counts_as_connected_for_90_seconds_after_its_last_answer() {
        assert!(!pc_connected(0, T0), "never answered");
        assert!(pc_connected(T0, T0));
        assert!(pc_connected(T0, T0 + CONNECTED_MS - 1));
        assert!(!pc_connected(T0, T0 + CONNECTED_MS));
        assert_eq!(pc_connected_until(T0), T0 + CONNECTED_MS);
        let book = PcLinkBook::new(0, String::new());
        book.synced(T0);
        assert!(book.connected(T0 + 45_000));
        assert!(!book.connected(T0 + 90_000));
    }

    #[test]
    fn sms_forward_fits_in_the_receiver_budget() {
        let full = Some((SMS_CONNECT_MS, SMS_READ_MS));
        assert_eq!(forward_timeouts(SMS_TOTAL_MS), full);
        assert_eq!(forward_timeouts(8_000), full);
        assert_eq!(forward_timeouts(6_000), Some((3_000, 3_000)));
        assert_eq!(forward_timeouts(2_000), Some((1_000, 1_000)));
        assert_eq!(forward_timeouts(SMS_MIN_FORWARD_MS), Some((500, 500)));
        assert_eq!(forward_timeouts(SMS_MIN_FORWARD_MS - 1), None);
        assert_eq!(forward_timeouts(-5_000), None);
        // Never more than what is left
        for left in (SMS_MIN_FORWARD_MS..=SMS_TOTAL_MS).step_by(250) {
            let (c, r) = forward_timeouts(left).unwrap();
            assert!(c > 0 && r > 0 && c + r <= left);
        }
    }
}
