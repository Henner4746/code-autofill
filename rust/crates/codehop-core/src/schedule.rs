//! When to ask Gmail and Outlook for new mail.
//!
//! Two schemes, both kept because their platforms differ:
//! - The app and the companion (`PollSchedule.kt`, `companion/src/sources/outlook.js`): mail is polled mostly in
//!   bursts. When a code is about to be needed (an OTP field asks for autofill, the app is opened, its
//!   notification is tapped, the extension asks the companion) every `burst_interval_ms` for `burst_window_ms`.
//!   A burst runs its full window even after a code arrived, because a second code (a resend, the next login step)
//!   often follows. Outside a burst mail is polled every `idle_interval_ms` while the screen is on (the PC counts
//!   as always on); with the screen off and no burst it is not polled at all.
//! - The extension (`extension/lib/burst.js`): a burst keeps polling until a code arrives that belongs to a
//!   waiting tab's site, or until it times out. An unrelated code (a newsletter login code for another service)
//!   does not end it.
//!
//! The companion extended a burst by restarting its window from the trigger (`now + window`); here a trigger never
//! shortens a running burst (`max(current, now + window)`), the app's rule, which gives the same end for every
//! trigger after the first.

use serde::{Deserialize, Serialize};

use crate::origin::registrable;

/// Time between two polls during a burst (app).
pub const BURST_INTERVAL_MS: i64 = 3_000;
/// Length of a burst (app).
pub const BURST_WINDOW_MS: i64 = 2 * 60_000;
/// 20 s with the screen on: a code mail shows up in the keyboard strip quickly even when no code field triggered
/// a burst (one small HTTPS request; negligible next to the lit screen).
pub const IDLE_INTERVAL_MS: i64 = 20_000;
/// How long to wait before deciding again when nothing is due (screen off without a burst).
pub const RECHECK_MS: i64 = IDLE_INTERVAL_MS;

/// What the mail loop does next: poll now, or wait `wait_ms` and ask again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub poll_now: bool,
    pub wait_ms: i64,
}

/// The intervals of one polling scheme.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PollConfig {
    pub burst_interval_ms: i64,
    pub burst_window_ms: i64,
    pub idle_interval_ms: i64,
    pub recheck_ms: i64,
}

impl PollConfig {
    /// The app's schedule.
    pub const ANDROID: PollConfig = PollConfig {
        burst_interval_ms: BURST_INTERVAL_MS,
        burst_window_ms: BURST_WINDOW_MS,
        idle_interval_ms: IDLE_INTERVAL_MS,
        recheck_ms: RECHECK_MS,
    };

    /// The companion's Outlook schedule from its configuration (`outlook.pollSeconds`, `burst.seconds`,
    /// `burst.intervalSeconds`; defaults 20, 120 and 3). Pass `screen_on = true`: the PC has no screen state.
    pub fn companion(
        poll_seconds: i64,
        burst_seconds: i64,
        burst_interval_seconds: i64,
    ) -> PollConfig {
        PollConfig {
            burst_interval_ms: burst_interval_seconds * 1000,
            burst_window_ms: burst_seconds * 1000,
            idle_interval_ms: poll_seconds * 1000,
            recheck_ms: poll_seconds * 1000,
        }
    }

    /// End of the burst for a trigger at `now`. A running burst is extended, never shortened.
    pub fn burst_until(&self, now: i64, current: i64) -> i64 {
        current.max(now + self.burst_window_ms)
    }

    pub fn in_burst(&self, now: i64, burst_until: i64) -> bool {
        now < burst_until
    }

    /// Time between two polls right now, or `None` when mail is not polled (screen off and no burst).
    pub fn interval(&self, now: i64, burst_until: i64, screen_on: bool) -> Option<i64> {
        if self.in_burst(now, burst_until) {
            Some(self.burst_interval_ms)
        } else if screen_on {
            Some(self.idle_interval_ms)
        } else {
            None
        }
    }

    /// `last_poll`: start of the last poll, 0 if there was none yet. `burst_until`: end of the current burst, 0 if
    /// there was none.
    pub fn plan(&self, now: i64, last_poll: i64, burst_until: i64, screen_on: bool) -> Plan {
        let Some(interval) = self.interval(now, burst_until, screen_on) else {
            return Plan {
                poll_now: false,
                wait_ms: self.recheck_ms,
            };
        };
        let elapsed = now - last_poll;
        // Never polled, due, or the clock went backwards: poll now
        if last_poll <= 0 || elapsed < 0 || elapsed >= interval {
            return Plan {
                poll_now: true,
                wait_ms: 0,
            };
        }
        Plan {
            poll_now: false,
            wait_ms: interval - elapsed,
        }
    }
}

/// [`PollConfig::burst_until`] with the app's schedule.
pub fn burst_until(now: i64, current: i64) -> i64 {
    PollConfig::ANDROID.burst_until(now, current)
}

/// [`PollConfig::in_burst`] with the app's schedule.
pub fn in_burst(now: i64, burst_until: i64) -> bool {
    PollConfig::ANDROID.in_burst(now, burst_until)
}

/// [`PollConfig::interval`] with the app's schedule.
pub fn interval(now: i64, burst_until: i64, screen_on: bool) -> Option<i64> {
    PollConfig::ANDROID.interval(now, burst_until, screen_on)
}

/// [`PollConfig::plan`] with the app's schedule.
pub fn plan(now: i64, last_poll: i64, burst_until: i64, screen_on: bool) -> Plan {
    PollConfig::ANDROID.plan(now, last_poll, burst_until, screen_on)
}

// ---------------------------------------------------------------------------------------------- extension burst

/// Registrable domains of the tabs that wait for a code (hosts without one, such as IP addresses, are left out),
/// without duplicates.
pub fn waiting_domains<S: AsRef<str>>(hosts: &[S]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for d in hosts.iter().filter_map(|h| registrable(h.as_ref())) {
        if !out.contains(&d) {
            out.push(d);
        }
    }
    out
}

/// Does a code with these login domains belong to one of the waiting sites? Compared by registrable domain on
/// both sides.
pub fn code_matches(code_domains: &[String], waiting: &[String]) -> bool {
    !waiting.is_empty()
        && code_domains
            .iter()
            .any(|d| registrable(d).is_some_and(|r| waiting.contains(&r)))
}

/// Does a newly arrived code (`None`: no code) end the burst? Without any waiting site that has a registrable
/// domain there is nothing to match against, so any code ends it.
pub fn ends_burst(code_domains: Option<&[String]>, waiting: &[String]) -> bool {
    match code_domains {
        None => false,
        Some(_) if waiting.is_empty() => true,
        Some(domains) => code_matches(domains, waiting),
    }
}

/// A running extension burst.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BurstState {
    /// End of the burst, epoch milliseconds (inclusive).
    pub until: i64,
    /// The right code arrived.
    pub found: bool,
}

/// Should the poll loop run another round?
pub fn should_poll(state: Option<&BurstState>, now: i64) -> bool {
    state.is_some_and(|s| !s.found && now <= s.until)
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: i64 = 1_800_000_000_000;

    /// Runs the mail loop's decisions from `from` to `to` and returns the times it polled. `wakes` end a wait
    /// early, as SyncService.burst() does.
    fn simulate(
        from: i64,
        to: i64,
        burst: impl Fn(i64) -> i64,
        screen_on: impl Fn(i64) -> bool,
        wakes: &[i64],
    ) -> Vec<i64> {
        let mut polls = Vec::new();
        let mut now = from;
        let mut last_poll = 0;
        while now < to {
            let p = plan(now, last_poll, burst(now), screen_on(now));
            if p.poll_now {
                polls.push(now);
                last_poll = now;
            } else {
                assert!(p.wait_ms > 0, "wait must be positive");
                let wake = wakes.iter().copied().find(|&w| w > now).unwrap_or(i64::MAX);
                now = (now + p.wait_ms).min(wake);
            }
        }
        polls
    }

    #[test]
    fn idle_with_screen_on_polls_every_20_seconds() {
        assert_eq!(
            plan(T0, 0, 0, true),
            Plan {
                poll_now: true,
                wait_ms: 0
            }
        );
        assert_eq!(
            plan(T0 + 10_000, T0, 0, true),
            Plan {
                poll_now: false,
                wait_ms: 10_000
            }
        );
        assert!(plan(T0 + IDLE_INTERVAL_MS, T0, 0, true).poll_now);
        let polls = simulate(T0, T0 + 10 * 60_000, |_| 0, |_| true, &[]);
        assert_eq!(polls.len(), 30);
        assert!(polls.windows(2).all(|w| w[1] - w[0] == IDLE_INTERVAL_MS));
    }

    #[test]
    fn screen_off_without_burst_never_polls() {
        assert_eq!(
            plan(T0, 0, 0, false),
            Plan {
                poll_now: false,
                wait_ms: RECHECK_MS
            }
        );
        assert!(simulate(T0, T0 + 60 * 60_000, |_| 0, |_| false, &[]).is_empty());
    }

    #[test]
    fn burst_polls_every_3_seconds_for_its_full_window() {
        let until = burst_until(T0, 0);
        assert_eq!(until, T0 + BURST_WINDOW_MS);
        // A burst starts with a poll right away, even if the last idle poll was only seconds ago
        assert!(plan(T0, T0 - 10_000, until, true).poll_now);
        assert_eq!(
            plan(T0 + 1_000, T0, until, true),
            Plan {
                poll_now: false,
                wait_ms: 2_000
            }
        );
        let polls = simulate(T0, until, |_| until, |_| true, &[]);
        assert_eq!(polls.len() as i64, BURST_WINDOW_MS / BURST_INTERVAL_MS);
        assert!(polls.windows(2).all(|w| w[1] - w[0] == BURST_INTERVAL_MS));
        // Still bursting just before the end: finding a code does not end it, only the window does
        assert_eq!(interval(until - 1, until, true), Some(BURST_INTERVAL_MS));
        assert_eq!(interval(until, until, true), Some(IDLE_INTERVAL_MS));
    }

    #[test]
    fn burst_also_polls_with_the_screen_off() {
        let until = burst_until(T0, 0);
        assert_eq!(interval(T0, until, false), Some(BURST_INTERVAL_MS));
        let polls = simulate(T0, T0 + 10 * 60_000, |_| until, |_| false, &[]);
        assert_eq!(polls.len(), 40);
        assert!(polls.iter().all(|&p| p < until));
    }

    #[test]
    fn a_new_trigger_extends_but_never_shortens_the_burst() {
        let first = burst_until(T0, 0);
        assert_eq!(
            burst_until(T0 + 60_000, first),
            T0 + 60_000 + BURST_WINDOW_MS
        );
        assert_eq!(burst_until(T0 - 30_000, first + 5_000), first + 5_000);
        assert!(!in_burst(first, first));
        assert!(in_burst(first - 1, first));
    }

    #[test]
    fn bursts_add_fast_polls_on_top_of_the_idle_rhythm() {
        // Screen on all hour, two logins: 2 bursts of 40 polls, the rest at 20 s
        let bursts = [T0 + 10 * 60_000, T0 + 40 * 60_000];
        let until = |now: i64| {
            bursts
                .iter()
                .filter(|&&b| b <= now)
                .map(|&b| burst_until(b, 0))
                .max()
                .unwrap_or(0)
        };
        let polls = simulate(T0, T0 + 60 * 60_000, until, |_| true, &bursts);
        let in_b = polls
            .iter()
            .filter(|&&p| bursts.iter().any(|&b| p >= b && p < b + BURST_WINDOW_MS))
            .count();
        assert_eq!(in_b, 80);
        assert!(
            polls.len() - in_b <= 3 * 56,
            "idle polls: {}",
            polls.len() - in_b
        );
    }

    #[test]
    fn clock_going_backwards_polls_instead_of_waiting_forever() {
        assert!(plan(T0, T0 + 3_600_000, 0, true).poll_now);
    }

    #[test]
    fn companion_schedule() {
        let c = PollConfig::companion(20, 120, 3);
        assert_eq!(
            c.plan(T0, T0 - 5_000, 0, true),
            Plan {
                poll_now: false,
                wait_ms: 15_000
            }
        );
        let until = c.burst_until(T0, 0);
        assert_eq!(until, T0 + 120_000);
        assert_eq!(c.interval(T0, until, true), Some(3_000));
    }

    fn v(d: &[&str]) -> Vec<String> {
        d.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn waiting_domains_of_the_tabs() {
        assert_eq!(
            waiting_domains(&[
                "login.contoso.com",
                "www.contoso.com",
                "shop.example.co.uk",
                "127.0.0.1",
                ""
            ]),
            ["contoso.com", "example.co.uk"]
        );
        assert!(waiting_domains::<&str>(&[]).is_empty());
    }

    #[test]
    fn a_code_for_the_waiting_site_ends_the_burst() {
        let waiting = waiting_domains(&["login.contoso.com"]);
        assert!(ends_burst(Some(&v(&["contoso.com"])), &waiting));
        assert!(ends_burst(Some(&v(&["accounts.contoso.com"])), &waiting));
        assert!(ends_burst(
            Some(&v(&["other.example", "contoso.com"])),
            &waiting
        ));
        assert!(!ends_burst(Some(&v(&["newsletter.example"])), &waiting));
        assert!(!ends_burst(
            Some(&v(&["contoso.com.evil.example"])),
            &waiting
        ));
        assert!(
            !ends_burst(Some(&[]), &waiting),
            "a code of unknown origin keeps the burst going"
        );
        assert!(!ends_burst(None, &waiting));
        let two = waiting_domains(&["login.contoso.com", "id.example.org"]);
        assert!(ends_burst(Some(&v(&["example.org"])), &two));
        assert!(!ends_burst(Some(&v(&["example.net"])), &two));
        // Without a waiting site with a registrable domain, any code ends the burst
        assert!(ends_burst(
            Some(&v(&["contoso.com"])),
            &waiting_domains(&["127.0.0.1"])
        ));
        assert!(ends_burst(Some(&[]), &[]));
    }

    #[test]
    fn should_poll_until_timeout_or_found() {
        let now = 1_000_000;
        assert!(should_poll(
            Some(&BurstState {
                until: now + 1,
                found: false
            }),
            now
        ));
        assert!(should_poll(
            Some(&BurstState {
                until: now,
                found: false
            }),
            now
        ));
        assert!(
            !should_poll(
                Some(&BurstState {
                    until: now - 1,
                    found: false
                }),
                now
            ),
            "timed out"
        );
        assert!(
            !should_poll(
                Some(&BurstState {
                    until: now + 1000,
                    found: true
                }),
                now
            ),
            "right code arrived"
        );
        assert!(!should_poll(None, now));
    }
}
