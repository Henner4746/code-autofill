//! The two background loops of the app's sync service.
//!
//! - Mail: Gmail and Outlook are read directly (after the user signed in in the app), mostly in bursts: every 3 s
//!   for 2 minutes once an OTP field asks for autofill or the app is opened, otherwise every 20 s while the screen
//!   is on (`codehop_core::schedule`). Where reading stopped is kept per account (a time cursor, and for Gmail a
//!   history id) and written to the settings only when it matters ([`crate::book::mail_cursor_due`]).
//! - PC (optional): a long poll of the paired companion, which also brings `used` events, so a code entered on the
//!   PC is greyed out here. Backs off from 2 s to a minute while the PC cannot be reached.
//!
//! Kotlin runs each loop on a thread of its own ([`Engine::run_mail_loop`], [`Engine::run_pc_loop`]) and answers
//! through [`EngineHost`]: access tokens (AppAuth and the Keystore stay in Kotlin), the settings, and what to show.
//! Since the loops run on Kotlin threads, every callback arrives on a thread the JVM already knows.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use codehop_core::Message;
use codehop_core::extract::extract_code;
use codehop_core::policy::{self, Trust as CoreTrust};
use codehop_core::schedule::PollConfig;
use codehop_core::services::Services;

use crate::book::{MAIL_OVERLAP_MS, mail_cursor_due};
use crate::codes::{CodeBook, UsedCode};
use crate::http::{Http, HttpError};
use crate::mailclients::{Endpoints, Gmail, Graph, MAX_NEW_MAILS};
use crate::pc::Pc;
use crate::{CODE_TTL_MS, Code, MailProvider, PcAddress, PcError, lock, now_ms};

// ---------------------------------------------------------------------------------------------- Kotlin side

/// The sign-in of an account cannot give an access token.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Error)]
pub enum TokenError {
    /// The sign-in expired or was revoked: only a new sign-in helps. `generation` is the account generation the
    /// token was read with (see Kotlin's `AuthPersist`).
    Reauth { generation: i64 },
    /// Anything else (network, timeout); tried again on the next poll.
    Failed { reason: String },
}

impl std::fmt::Display for TokenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TokenError::Reauth { generation } => {
                write!(f, "sign in again (generation {generation})")
            }
            TokenError::Failed { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for TokenError {}

impl From<uniffi::UnexpectedUniFFICallbackError> for TokenError {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        TokenError::Failed { reason: e.reason }
    }
}

/// What the mail loop is doing, for the ongoing notification.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum MailStatus {
    /// No account to poll.
    Idle,
    /// The last poll of these accounts worked.
    Ready { providers: Vec<MailProvider> },
    /// No account could be polled.
    Failed,
}

/// The connection to the paired PC, for the ongoing notification.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum PcStatus {
    NotPaired,
    Offline,
    Connected,
    Unreachable,
}

/// What the engine needs from the app. Called on the loop threads (Kotlin threads); answers must not block for
/// long, except [`EngineHost::access_token`], which may refresh the token over the network.
#[uniffi::export(callback_interface)]
pub trait EngineHost: Send + Sync {
    /// Something to do in the background: an active account or a paired PC.
    fn should_run(&self) -> bool;
    /// Nothing to do: stop the service unless a newer start came in meanwhile (`stopSelfResult`). True when it
    /// stops; the mail loop then ends.
    fn stop_self(&self) -> bool;
    /// Accounts that are signed in and usable.
    fn active_accounts(&self) -> Vec<MailProvider>;
    /// The account's generation; every sign-in and sign-out changes it.
    fn generation(&self, provider: MailProvider) -> i64;
    /// A valid access token, refreshed first when `force_refresh` (once after a 401).
    fn access_token(
        &self,
        provider: MailProvider,
        force_refresh: bool,
    ) -> Result<String, TokenError>;
    /// The sign-in no longer works; polling for this account stops until the user signs in again.
    fn reauth_required(&self, provider: MailProvider, generation: i64);
    /// An account started or stopped failing (see [`mail_failing`]): the main screen shows it.
    fn status_changed(&self);
    /// The screen is on (outside a burst mail is only polled then).
    fn screen_on(&self) -> bool;
    /// The time from which this account's mail is read, as written to the settings (0 = none).
    fn mail_cursor(&self, provider: MailProvider) -> i64;
    fn set_mail_cursor(&self, provider: MailProvider, value: i64);
    /// The Gmail history id to continue from (empty = search by time first).
    fn gmail_history_id(&self) -> String;
    fn set_gmail_history_id(&self, value: String);
    /// Address and token of the paired PC, `None` when not paired.
    fn pc_address(&self) -> Option<PcAddress>;
    /// The PC answered at `now`.
    fn pc_synced(&self, now: i64);
    /// The PC could not be reached.
    fn pc_failed(&self, error: PcError);
    /// A new code was stored in the [`CodeBook`]: notification, clipboard, screen.
    fn code_added(&self, code: Code);
    /// A code was used on another device (or this one, echoed back): grey out, drop its notification.
    fn code_used(&self, used: UsedCode);
    fn mail_status(&self, status: MailStatus);
    fn pc_status(&self, status: PcStatus);
}

// ---------------------------------------------------------------------------------------------- Signals

/// A wake-up that is not lost when nobody waits yet (like a semaphore whose permits are drained after each wait).
#[derive(Debug, Default)]
struct Signal {
    pending: Mutex<bool>,
    cv: Condvar,
}

impl Signal {
    fn notify(&self) {
        *lock(&self.pending) = true;
        self.cv.notify_all();
    }

    /// Wakes the waiters without leaving a pending wake-up (they look at `running`).
    fn poke(&self) {
        let _g = lock(&self.pending);
        self.cv.notify_all();
    }

    /// Waits up to `ms`, until notified, or until `running` is false.
    fn wait(&self, ms: i64, running: &AtomicBool) {
        let deadline = Instant::now() + Duration::from_millis(ms.max(0) as u64);
        let mut g = lock(&self.pending);
        loop {
            if *g {
                *g = false;
                return;
            }
            let now = Instant::now();
            if !running.load(Ordering::SeqCst) || now >= deadline {
                return;
            }
            g = self
                .cv
                .wait_timeout(g, deadline - now)
                .map(|(g, _)| g)
                .unwrap_or_else(|e| e.into_inner().0);
        }
    }
}

/// State shared by the loops and the rest of the app, which may change it before the service runs: the burst,
/// the wake-ups and which accounts are failing. One per process ([`Shared::global`]); tests make their own.
#[derive(Debug, Default)]
pub struct Shared {
    burst_until: AtomicI64,
    mail: Signal,
    pc: Signal,
    failing: [AtomicBool; 2],
}

impl Shared {
    pub fn global() -> Arc<Shared> {
        static GLOBAL: OnceLock<Arc<Shared>> = OnceLock::new();
        GLOBAL.get_or_init(|| Arc::new(Shared::default())).clone()
    }

    /// A code is about to be needed: poll mail every few seconds for the burst window. A running burst is
    /// extended, never shortened.
    pub fn burst(&self, now: i64, poll: &PollConfig) {
        let current = self.burst_until.load(Ordering::SeqCst);
        self.burst_until
            .fetch_max(poll.burst_until(now, current), Ordering::SeqCst);
        self.wake();
    }

    pub fn burst_until(&self) -> i64 {
        self.burst_until.load(Ordering::SeqCst)
    }

    pub fn wake(&self) {
        self.mail.notify();
        self.pc.notify();
    }

    pub fn wake_pc(&self) {
        self.pc.notify();
    }

    pub fn failing(&self, p: MailProvider) -> bool {
        self.failing[p.index()].load(Ordering::SeqCst)
    }

    /// Returns whether it changed.
    fn set_failing(&self, p: MailProvider, value: bool) -> bool {
        self.failing[p.index()].swap(value, Ordering::SeqCst) != value
    }
}

/// A code is about to be needed (an OTP field asks for autofill, the app was opened or its notification tapped):
/// poll mail every 3 s for the next 2 minutes.
#[uniffi::export]
pub fn burst(now: i64) {
    Shared::global().burst(now, &PollConfig::ANDROID);
}

/// Lets both loops decide again right away, e.g. after a sign-in, a sign-out or a change of the PC settings.
#[uniffi::export]
pub fn wake() {
    Shared::global().wake();
}

/// Lets the PC loop try again right away (the network came back, or a pairing was saved).
#[uniffi::export]
pub fn wake_pc() {
    Shared::global().wake_pc();
}

/// The last mail poll of this account failed (network, rate limit, server error). In memory only.
#[uniffi::export]
pub fn mail_failing(provider: MailProvider) -> bool {
    Shared::global().failing(provider)
}

// ---------------------------------------------------------------------------------------------- Engine

/// Waits and pauses of the loops; [`Timing::ANDROID`] in the app, shorter in tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timing {
    pub poll: PollConfig,
    /// Longest wait of a loop that has nothing to do (no account, screen off without a burst, not paired). The
    /// events that give it work end the wait early; this only bounds the delay should one of them be missed.
    pub idle_wait_ms: i64,
    /// Longest wait of the PC loop while offline; the network callback normally ends it much earlier.
    pub offline_wait_ms: i64,
    /// An account answered 429: it is left alone this long.
    pub rate_limit_pause_ms: i64,
    pub backoff_start_ms: i64,
    pub backoff_max_ms: i64,
    /// The PC loop starts by asking for codes received this long ago.
    pub pc_lookback_ms: i64,
}

impl Timing {
    pub const ANDROID: Timing = Timing {
        poll: PollConfig::ANDROID,
        idle_wait_ms: 30 * 60_000,
        offline_wait_ms: 5 * 60_000,
        rate_limit_pause_ms: 60_000,
        backoff_start_ms: 2_000,
        backoff_max_ms: 60_000,
        pc_lookback_ms: 5 * 60_000,
    };
}

/// Where reading one account's mail stopped, current in memory; the settings get it only every few minutes or
/// after new mail was read. `written` is the value in the settings, so a reset there (sign-out, new sign-in) is
/// noticed; `last_mail_at` is the last poll that read new mail.
#[derive(Clone, Copy, Debug)]
struct Cursor {
    generation: i64,
    value: i64,
    written: i64,
    last_mail_at: i64,
}

/// Mails already read (by "provider:id"), the most recent 500.
const SEEN_MAX: usize = 500;

#[derive(Debug, Default)]
struct MailState {
    seen: VecDeque<String>,
    cursors: HashMap<MailProvider, Cursor>,
    rate_limited_until: HashMap<MailProvider, i64>,
}

impl MailState {
    fn seen(&self, key: &str) -> bool {
        self.seen.iter().any(|k| k == key)
    }

    fn remember(&mut self, key: String) {
        if self.seen(&key) {
            return;
        }
        self.seen.push_back(key);
        if self.seen.len() > SEEN_MAX {
            self.seen.pop_front();
        }
    }
}

/// Why one account's poll failed.
#[derive(Debug)]
enum PollError {
    /// Polling stops until the user signs in again.
    Reauth(i64),
    Http(HttpError),
    Token,
}

impl From<HttpError> for PollError {
    fn from(e: HttpError) -> Self {
        PollError::Http(e)
    }
}

/// The sync service's background work. Create it once per service, start both loops on threads of their own,
/// and [`Engine::stop`] it when the service is destroyed.
#[derive(uniffi::Object)]
pub struct Engine {
    host: Box<dyn EngineHost>,
    codes: Arc<CodeBook>,
    shared: Arc<Shared>,
    http: Http,
    endpoints: Endpoints,
    timing: Timing,
    running: AtomicBool,
    online: AtomicBool,
    /// Ends the PC loop's back-off sleep when the engine stops.
    stopped: Signal,
    mail: Mutex<MailState>,
}

#[uniffi::export]
impl Engine {
    /// `codes` is the app's code list (Kotlin's `CodeRepo`), which new codes are added to.
    #[uniffi::constructor]
    pub fn new(host: Box<dyn EngineHost>, codes: Arc<CodeBook>) -> Arc<Self> {
        Arc::new(Engine::with(
            host,
            codes,
            Shared::global(),
            Endpoints::default(),
            Timing::ANDROID,
        ))
    }

    /// The default network is usable (it exists and this app is not blocked from it). Both loops look at it before
    /// every poll; it is pushed by the network callback, so asking costs nothing.
    pub fn set_online(&self, online: bool) {
        self.online.store(online, Ordering::SeqCst);
    }

    /// Ends both loops: waits end at once, a request in flight is finished first.
    pub fn stop(&self) {
        self.running.store(false, Ordering::SeqCst);
        self.shared.mail.poke();
        self.shared.pc.poke();
        self.stopped.poke();
    }

    /// The mail loop (Gmail, Outlook). Returns when the engine stops, or when nothing is left to do and the
    /// service stopped itself.
    pub fn run_mail_loop(&self) {
        let mut last_poll = 0i64;
        while self.running() {
            if !self.host.should_run() {
                // Nothing signed in (or every sign-in expired) and no PC paired: nothing to do in the background.
                if self.host.stop_self() {
                    return;
                }
                self.pause(self.timing.poll.recheck_ms);
                continue;
            }
            let accounts = self.host.active_accounts();
            if accounts.is_empty() {
                self.host.mail_status(MailStatus::Idle);
                // Nothing to poll until a sign-in, which wakes the loop
                self.pause(self.timing.idle_wait_ms);
                continue;
            }
            let now = now_ms();
            let until = self.shared.burst_until();
            let screen_on = self.host.screen_on();
            let plan = self.timing.poll.plan(now, last_poll, until, screen_on);
            if !plan.poll_now {
                // Screen off and no burst: nothing is due until the screen turns on or a burst starts, and both
                // wake the loop, so it does not need to look again every few seconds
                let idle = self.timing.poll.interval(now, until, screen_on).is_none();
                self.pause(if idle {
                    self.timing.idle_wait_ms
                } else {
                    plan.wait_ms
                });
                continue;
            }
            last_poll = now;
            if !self.online() {
                continue;
            }
            let mut ok = Vec::new();
            for p in accounts {
                let limited = lock(&self.mail)
                    .rate_limited_until
                    .get(&p)
                    .copied()
                    .unwrap_or(0);
                if now < limited {
                    continue;
                }
                match self.poll_provider(p) {
                    Ok(()) => {
                        ok.push(p);
                        self.set_failing(p, false);
                    }
                    Err(PollError::Reauth(generation)) => {
                        self.set_failing(p, false);
                        self.host.reauth_required(p, generation);
                    }
                    Err(PollError::Http(e)) => {
                        self.set_failing(p, true);
                        if e.status() == Some(429) {
                            lock(&self.mail)
                                .rate_limited_until
                                .insert(p, now + self.timing.rate_limit_pause_ms);
                        }
                    }
                    Err(PollError::Token) => self.set_failing(p, true),
                }
            }
            // A burst keeps running after a code was found: a resend or the next login step often brings another one
            self.host.mail_status(if ok.is_empty() {
                MailStatus::Failed
            } else {
                MailStatus::Ready { providers: ok }
            });
        }
    }

    /// The PC loop (long poll of the paired companion). Returns when the engine stops.
    pub fn run_pc_loop(&self) {
        let mut since = now_ms() - self.timing.pc_lookback_ms;
        let mut after = since;
        let mut backoff = self.timing.backoff_start_ms;
        let mut connected = false;
        while self.running() {
            let Some(link) = self.host.pc_address() else {
                self.host.pc_status(PcStatus::NotPaired);
                // Pairing or saving a PC address wakes this wait
                self.pause_pc(self.timing.idle_wait_ms);
                continue;
            };
            if !self.online() {
                self.host.pc_status(PcStatus::Offline);
                // The network coming back ends this wait, as do the screen turning on and pairing
                self.pause_pc(self.timing.offline_wait_ms);
                continue;
            }
            let pc = Pc {
                http: &self.http,
                address: &link,
            };
            let round = (|| -> Result<(), PcError> {
                if !connected {
                    pc.recent(now_ms())?;
                    connected = true;
                    self.host.pc_synced(now_ms());
                    self.host.pc_status(PcStatus::Connected);
                }
                let w = pc.wait(since, after, now_ms())?;
                let newest = w.codes.iter().map(|c| c.received_at).max().unwrap_or(since);
                for c in w.codes {
                    self.deliver(c);
                }
                // Used on another device (or echoed back after this phone reported it): grey out
                for id in w.used {
                    if let Some(u) = self.codes.mark_used(id) {
                        self.host.code_used(u);
                    }
                }
                since = since.max(newest).max(w.now - 60_000);
                after = w.now;
                // In memory after every long poll; the settings only when the link came back or every few minutes
                self.host.pc_synced(now_ms());
                Ok(())
            })();
            match round {
                Ok(()) => {
                    backoff = self.timing.backoff_start_ms;
                    self.host.pc_status(PcStatus::Connected);
                }
                Err(e) => {
                    connected = false;
                    self.host.pc_failed(e);
                    self.host.pc_status(PcStatus::Unreachable);
                    self.stopped.wait(backoff, &self.running);
                    backoff = (backoff * 2).min(self.timing.backoff_max_ms);
                }
            }
        }
    }
}

impl Engine {
    /// An engine with its own shared state, endpoints and timing (tests).
    pub fn with(
        host: Box<dyn EngineHost>,
        codes: Arc<CodeBook>,
        shared: Arc<Shared>,
        endpoints: Endpoints,
        timing: Timing,
    ) -> Engine {
        Engine {
            host,
            codes,
            shared,
            http: Http::new(),
            endpoints,
            timing,
            running: AtomicBool::new(true),
            online: AtomicBool::new(true),
            stopped: Signal::default(),
            mail: Mutex::new(MailState::default()),
        }
    }

    fn running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    fn online(&self) -> bool {
        self.online.load(Ordering::SeqCst)
    }

    /// Waits up to `ms`; a burst, a sign-in change or the screen turning on ends the wait early.
    fn pause(&self, ms: i64) {
        self.shared.mail.wait(ms, &self.running);
    }

    /// Waits up to `ms` for a pairing or a settings change.
    fn pause_pc(&self, ms: i64) {
        self.shared.pc.wait(ms, &self.running);
    }

    fn set_failing(&self, p: MailProvider, value: bool) {
        if self.shared.set_failing(p, value) {
            self.host.status_changed();
        }
    }

    /// Adds a code to the list; the app shows it if it is new.
    fn deliver(&self, code: Code) {
        if self.codes.add(code.clone(), now_ms()) {
            self.host.code_added(code);
        }
    }

    /// Runs `f` with an access token. On a 401 the token is refreshed once and `f` retried; a second 401 means the
    /// sign-in no longer works and the user must sign in again.
    fn with_fresh_token<T>(
        &self,
        p: MailProvider,
        generation: i64,
        mut f: impl FnMut(&str) -> Result<T, HttpError>,
    ) -> Result<T, PollError> {
        let token = |force| match self.host.access_token(p, force) {
            Ok(t) => Ok(t),
            Err(TokenError::Reauth { generation }) => Err(PollError::Reauth(generation)),
            Err(TokenError::Failed { .. }) => Err(PollError::Token),
        };
        match f(&token(false)?) {
            Err(e) if e.status() == Some(401) => {}
            other => return other.map_err(PollError::Http),
        }
        match f(&token(true)?) {
            Err(e) if e.status() == Some(401) => Err(PollError::Reauth(generation)),
            other => other.map_err(PollError::Http),
        }
    }

    fn poll_provider(&self, p: MailProvider) -> Result<(), PollError> {
        let generation = self.host.generation(p);
        let now = now_ms();
        let stored = self.host.mail_cursor(p);
        let mut cursor = {
            let mut st = lock(&self.mail);
            *st.cursors
                .entry(p)
                .and_modify(|c| {
                    if c.generation != generation || c.written != stored {
                        *c = Cursor {
                            generation,
                            value: stored,
                            written: stored,
                            last_mail_at: 0,
                        };
                    }
                })
                .or_insert(Cursor {
                    generation,
                    value: stored,
                    written: stored,
                    last_mail_at: 0,
                })
        };
        let since = cursor.value.max(now - CODE_TTL_MS) - MAIL_OVERLAP_MS;
        let mut history_id = None;
        let messages = self.with_fresh_token(p, generation, |token| match p {
            MailProvider::Google => {
                let gmail = Gmail {
                    http: &self.http,
                    base: &self.endpoints.gmail,
                    token,
                };
                let (ids, h) = self.gmail_new_ids(&gmail, cursor.value, since, now)?;
                history_id = Some(h);
                let mut out = Vec::new();
                for id in ids {
                    if lock(&self.mail).seen(&key(p, &id)) {
                        continue;
                    }
                    let m = gmail.message(&id, now)?;
                    if m.skip {
                        // Sent by the user, or a draft: never a code for them
                        lock(&self.mail).remember(key(p, &id));
                        continue;
                    }
                    out.push(m.message);
                }
                Ok(out)
            }
            MailProvider::Microsoft => {
                let graph = Graph {
                    http: &self.http,
                    base: &self.endpoints.graph,
                    token,
                };
                let list = graph.new_messages(since, now)?;
                let st = lock(&self.mail);
                Ok(list
                    .into_iter()
                    .filter(|m| !st.seen(&key(p, &m.id)))
                    .collect())
            }
        })?;
        // Signed out (or signed in again) while this poll ran: drop its results instead of bringing anything back
        if self.host.generation(p) != generation {
            return Ok(());
        }
        for m in &messages {
            lock(&self.mail).remember(key(p, &m.id));
            if now - m.received_at > CODE_TTL_MS {
                continue;
            }
            if let Some(code) = mail_code(p, m, now) {
                self.deliver(code);
            }
        }
        if self.host.generation(p) != generation {
            return Ok(());
        }
        cursor.value = now;
        if !messages.is_empty() {
            cursor.last_mail_at = now;
        }
        // New mail was read: written at once and again once the search overlap has passed, so a restarted service
        // does not read that mail and offer its codes a second time
        if mail_cursor_due(
            now,
            cursor.written,
            !messages.is_empty(),
            cursor.last_mail_at,
        ) {
            self.host.set_mail_cursor(p, now);
            cursor.written = now;
        }
        lock(&self.mail).cursors.insert(p, cursor);
        if let Some(h) = history_id.filter(|h| *h != self.host.gmail_history_id()) {
            self.host.set_gmail_history_id(h);
        }
        Ok(())
    }

    /// New Gmail message ids and the history id to store once they are processed. Normally history.list from the
    /// stored id: only mail added since the last poll, one small request. A search by time is used for the first
    /// poll, after a longer pause (a history spanning a whole night would list every mail of it, although only the
    /// last 10 minutes matter) and when Google answers 404 because the history id expired.
    fn gmail_new_ids(
        &self,
        gmail: &Gmail,
        cursor: i64,
        since: i64,
        now: i64,
    ) -> Result<(Vec<String>, String), HttpError> {
        let start = self.host.gmail_history_id();
        if !start.is_empty() && cursor > 0 && now - cursor < CODE_TTL_MS {
            match gmail.history(&start) {
                Ok(h) => {
                    let skip = h.ids.len().saturating_sub(MAX_NEW_MAILS);
                    let ids = h.ids[skip..].to_vec();
                    return Ok((ids, h.history_id.unwrap_or(start)));
                }
                Err(e) if e.status() == Some(404) => {}
                Err(e) => return Err(e),
            }
        }
        // Take the mailbox position first, so a mail arriving during the search is still found next time
        let history_id = gmail.current_history_id()?;
        Ok((gmail.new_message_ids(since)?, history_id))
    }
}

fn key(p: MailProvider, id: &str) -> String {
    format!("{}:{id}", p.index())
}

/// The code in a mail, with the same sender check as the companion: spam folder, DMARC/DKIM of the topmost
/// Authentication-Results header. The service name is shown only for a verified sender; otherwise the display
/// name the sender chose (Gmail: the address when there is none).
pub fn mail_code(p: MailProvider, m: &Message, now: i64) -> Option<Code> {
    let found = extract_code(&m.full_text(), now)?;
    let v = policy::classify(Services::shared(), m, &found);
    let name = if v.trust == CoreTrust::Trusted {
        v.service.map(|s| s.name.clone())
    } else if !m.from_name.is_empty() {
        Some(m.from_name.clone())
    } else if p == MailProvider::Google && !m.from.is_empty() {
        Some(m.from.clone())
    } else {
        None
    };
    let source = p.source().as_str();
    Some(Code::new(
        format!("{source}-{}", m.id),
        found.code,
        source,
        name,
        m.from.clone(),
        m.received_at,
        m.received_at + CODE_TTL_MS,
        v.trust.into(),
        v.finance,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_is_extended_never_shortened() {
        let s = Shared::default();
        s.burst(1_000, &PollConfig::ANDROID);
        assert_eq!(s.burst_until(), 1_000 + PollConfig::ANDROID.burst_window_ms);
        s.burst(500, &PollConfig::ANDROID);
        assert_eq!(s.burst_until(), 1_000 + PollConfig::ANDROID.burst_window_ms);
        s.burst(61_000, &PollConfig::ANDROID);
        assert_eq!(
            s.burst_until(),
            61_000 + PollConfig::ANDROID.burst_window_ms
        );
    }

    #[test]
    fn a_wake_before_the_wait_is_not_lost_and_drained_after() {
        let s = Signal::default();
        let running = AtomicBool::new(true);
        s.notify();
        s.notify();
        let t = Instant::now();
        s.wait(5_000, &running);
        assert!(t.elapsed() < Duration::from_secs(1));
        let t = Instant::now();
        s.wait(50, &running);
        assert!(
            t.elapsed() >= Duration::from_millis(50),
            "both wake-ups were drained"
        );
    }

    #[test]
    fn failing_changes_are_reported_once() {
        let s = Shared::default();
        assert!(s.set_failing(MailProvider::Google, true));
        assert!(!s.set_failing(MailProvider::Google, true));
        assert!(s.failing(MailProvider::Google));
        assert!(!s.failing(MailProvider::Microsoft));
        assert!(s.set_failing(MailProvider::Google, false));
    }

    #[test]
    fn mail_names_follow_the_sender_check() {
        let mut m = Message {
            source: codehop_core::Source::Gmail,
            id: "m1".into(),
            from: "noreply@github.com".into(),
            from_name: "GitHub".into(),
            subject: "Your GitHub launch code".into(),
            text: "Your code is 482913".into(),
            received_at: 1_800_000_000_000,
            auth_results: vec!["mx.google.com; dmarc=pass header.from=github.com".into()],
            spam: false,
        };
        let c = mail_code(MailProvider::Google, &m, m.received_at).unwrap();
        assert_eq!(
            (c.id.as_str(), c.code.as_str(), c.source.as_str()),
            ("gmail-m1", "482913", "gmail")
        );
        assert_eq!(c.service.as_deref(), Some("GitHub"));
        assert_eq!(c.trust, crate::Trust::Trusted);
        assert_eq!(c.expires_at, m.received_at + CODE_TTL_MS);
        // Not verified: the name the sender chose, or for Gmail the address
        m.auth_results.clear();
        m.from_name = "Totally GitHub".into();
        let c = mail_code(MailProvider::Google, &m, m.received_at).unwrap();
        assert_eq!(c.service.as_deref(), Some("Totally GitHub"));
        assert_eq!(c.caution, Some(crate::Caution::Unverified));
        m.from_name.clear();
        assert_eq!(
            mail_code(MailProvider::Google, &m, m.received_at)
                .unwrap()
                .service
                .as_deref(),
            Some("noreply@github.com")
        );
        m.source = codehop_core::Source::Outlook;
        assert_eq!(
            mail_code(MailProvider::Microsoft, &m, m.received_at)
                .unwrap()
                .service,
            None
        );
        // No code, no entry
        m.subject.clear();
        m.text = "Hello".into();
        assert_eq!(mail_code(MailProvider::Microsoft, &m, m.received_at), None);
    }
}
