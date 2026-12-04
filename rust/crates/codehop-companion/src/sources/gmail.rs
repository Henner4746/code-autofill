//! Gmail over IMAP with an app password, push via IDLE (port of companion/src/sources/gmail.js).
//!
//! Two connections: "All Mail" (`\All`, which also has mails that filters send past the inbox) and Spam (`\Junk`,
//! which "All Mail" does not include). Read-only (EXAMINE): nothing is marked as read.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{Notify, watch};
use tokio::time::Instant;

use super::gmail_body::{self, MetaRow, WHOLE_BELOW};
use super::net::{self, Endpoint};
use super::{OnMessage, SharedStatus, Source, SourceStatus};
use crate::imap::client::{Client, ImapError};
use crate::ingest::Message;
use crate::log::Log;
use crate::t;

/// Highest UID IMAP allows (RFC 3501 nz-number).
pub const MAX_UID: u32 = 4_294_967_295;
/// A mail whose text could not be loaded is tried again after RETRY_MS, at most MAX_TRIES times in all.
pub const RETRY_MS: i64 = 5000;
pub const MAX_TRIES: u32 = 3;
/// IDLE is ended and started again after this long, which also shows a dead connection.
pub const MAX_IDLE: Duration = Duration::from_secs(5 * 60);
/// Mails of this period before the start are read on the first connect.
pub const CATCH_UP_SECONDS: i64 = 600;

#[derive(Clone)]
pub struct GmailOptions {
    pub user: String,
    pub app_password: String,
    pub endpoint: Endpoint,
    pub on_message: OnMessage,
    pub log: Log,
    /// Messages shorter than this are read from the first FETCH; tests set 0 to take the part-by-part path.
    pub whole_below: usize,
}

impl GmailOptions {
    pub fn gmail(user: &str, app_password: &str, on_message: OnMessage, log: Log) -> GmailOptions {
        GmailOptions {
            user: user.to_string(),
            app_password: app_password.to_string(),
            endpoint: Endpoint::Tls {
                host: "imap.gmail.com".into(),
                port: 993,
            },
            on_message,
            log,
            whole_below: WHOLE_BELOW,
        }
    }
}

struct Watcher {
    status: SharedStatus,
    nudge: Arc<Notify>,
    stop: watch::Sender<bool>,
}

/// The running Gmail source (both folders).
pub struct Gmail {
    watchers: Vec<Watcher>,
}

/// Starts watching `\All` and `\Junk`.
pub fn start_gmail(opts: GmailOptions) -> Gmail {
    let pass: String = opts.app_password.split_whitespace().collect();
    let watchers = ["\\All", "\\Junk"]
        .into_iter()
        .map(|special_use| {
            let name = if special_use == "\\Junk" {
                "gmail/spam"
            } else {
                "gmail/all"
            };
            let status = Arc::new(Mutex::new(SourceStatus::new(name)));
            let nudge = Arc::new(Notify::new());
            let (stop, stop_rx) = watch::channel(false);
            let task = Task {
                name,
                special_use,
                user: opts.user.clone(),
                pass: pass.clone(),
                endpoint: opts.endpoint.clone(),
                on_message: opts.on_message.clone(),
                log: opts.log.clone(),
                whole_below: opts.whole_below,
                status: status.clone(),
                nudge: nudge.clone(),
            };
            tokio::spawn(task.run(stop_rx));
            Watcher {
                status,
                nudge,
                stop,
            }
        })
        .collect();
    Gmail { watchers }
}

impl Source for Gmail {
    /// A quick NOOP makes the server report new messages.
    fn nudge(&self) {
        for w in &self.watchers {
            w.nudge.notify_one();
        }
    }

    fn status(&self) -> Vec<SourceStatus> {
        self.watchers
            .iter()
            .map(|w| w.status.lock().unwrap().clone())
            .collect()
    }

    fn stop(&self) {
        for w in &self.watchers {
            let _ = w.stop.send(true);
        }
    }
}

struct Task {
    name: &'static str,
    special_use: &'static str,
    user: String,
    pass: String,
    endpoint: Endpoint,
    on_message: OnMessage,
    log: Log,
    whole_below: usize,
    status: SharedStatus,
    nudge: Arc<Notify>,
}

/// What survives a reconnect.
#[derive(Default)]
struct State {
    last_uid: Option<u32>,
    uid_validity: Option<u32>,
    /// uid -> (tries, time of the last counted try)
    failures: HashMap<u32, (u32, i64)>,
    retry_at: Option<Instant>,
    connected: bool,
}

enum End {
    /// The folder is not visible over IMAP: no retry.
    Missing,
}

fn is_auth_failure(e: &ImapError) -> bool {
    match e {
        ImapError::Refused { code, text, .. } => {
            code.as_deref()
                .is_some_and(|c| c.to_ascii_uppercase().contains("AUTHENTICATIONFAILED"))
                || text.to_ascii_uppercase().contains("AUTHENTICATIONFAILED")
                || text.to_ascii_lowercase().contains("invalid credentials")
        }
        _ => false,
    }
}

fn is_eof(e: &ImapError) -> bool {
    matches!(e, ImapError::Io(io) if io.kind() == std::io::ErrorKind::UnexpectedEof)
}

impl Task {
    fn set_state(&self, key: &str) {
        self.status.lock().unwrap().state = t!(key);
    }

    fn set_error(&self, e: Option<String>) {
        self.status.lock().unwrap().error = e;
    }

    async fn run(self, mut stop: watch::Receiver<bool>) {
        let mut st = State::default();
        let mut backoff = Duration::from_millis(2000);
        loop {
            if *stop.borrow() {
                return;
            }
            self.set_state("state.connecting");
            st.connected = false;
            let result = tokio::select! {
                r = self.session(&mut st, &mut backoff) => r,
                _ = crate::server::stopped(&mut stop) => return,
            };
            match result {
                Ok(End::Missing) => return,
                Err(e) => {
                    if st.connected {
                        // An error on an open connection; a plain close by the server is not one
                        if !is_eof(&e) {
                            let msg = e.to_string();
                            self.log
                                .warn(t!("gmail.error", name = self.name, message = msg));
                            self.set_error(Some(msg));
                        }
                    } else {
                        let msg = if is_auth_failure(&e) {
                            t!("gmail.authFailed")
                        } else {
                            e.to_string()
                        };
                        self.log.warn(format!("[{}] {msg}", self.name));
                        self.set_error(Some(msg));
                    }
                    self.set_state("state.disconnected");
                }
            }
            tokio::select! {
                _ = tokio::time::sleep(backoff) => {}
                _ = crate::server::stopped(&mut stop) => return,
            }
            backoff = (backoff * 2).min(Duration::from_secs(60));
        }
    }

    async fn session(&self, st: &mut State, backoff: &mut Duration) -> Result<End, ImapError> {
        let stream = net::connect(&self.endpoint).await?;
        let mut c = Client::connect(stream).await?;
        c.login(&self.user, &self.pass).await?;
        let boxes = c.list().await?;
        let Some(mb) = boxes.into_iter().find(|b| {
            b.special_use()
                .is_some_and(|s| s.eq_ignore_ascii_case(self.special_use))
        }) else {
            let msg = t!("gmail.folderMissing", folder = self.special_use);
            self.log.warn(format!("[{}] {msg}", self.name));
            self.set_error(Some(msg));
            self.set_state("state.missing");
            c.logout().await;
            return Ok(End::Missing);
        };
        let opened = c.examine(&mb.raw_name).await?;
        if st.uid_validity.is_some() && opened.uid_validity != st.uid_validity {
            st.last_uid = None;
            st.failures.clear();
        }
        st.uid_validity = opened.uid_validity;
        if st.last_uid.is_none() {
            // On start: catch up on the mails of the last 10 minutes
            let since = crate::util::now_ms() / 1000 - CATCH_UP_SECONDS;
            let uids = c.uid_search(&format!("X-GM-RAW \"after:{since}\"")).await?;
            // Those mails are read by process_new below, with its retries, instead of being skipped when one fails
            st.last_uid = Some(match uids.iter().min() {
                Some(min) => min - 1,
                None => opened.uid_next.unwrap_or(1).saturating_sub(1),
            });
        }
        *backoff = Duration::from_millis(2000);
        st.connected = true;
        st.retry_at = None;
        self.set_error(None);
        self.set_state("state.idle");
        self.log
            .info(t!("gmail.connected", name = self.name, path = mb.name));
        // After every (re)connect: the catch-up above, and a mail whose retry came while the connection was down
        self.process_new(&mut c, st).await?;
        loop {
            if c.exists_seen {
                c.exists_seen = false;
                self.process_new(&mut c, st).await?;
                continue;
            }
            let tag = c.idle_start().await?;
            let deadline = Instant::now() + MAX_IDLE;
            let mut nudged = false;
            let mut retry = false;
            loop {
                let retry_at = st.retry_at;
                tokio::select! {
                    r = c.readable() => {
                        r?;
                        c.idle_read().await?;
                        if c.exists_seen {
                            break;
                        }
                    }
                    _ = self.nudge.notified() => {
                        nudged = true;
                        break;
                    }
                    _ = sleep_until_opt(retry_at) => {
                        st.retry_at = None;
                        retry = true;
                        break;
                    }
                    _ = tokio::time::sleep_until(deadline) => break,
                }
            }
            c.idle_done(&tag).await?;
            if nudged {
                c.noop().await?;
            }
            if c.exists_seen || nudged || retry {
                c.exists_seen = false;
                self.process_new(&mut c, st).await?;
            }
        }
    }

    /// Reads the mails after `last_uid`. Errors that end the connection are returned; a refused command is
    /// logged and the mail tried again later.
    async fn process_new<S: AsyncRead + AsyncWrite + Unpin>(
        &self,
        c: &mut Client<S>,
        st: &mut State,
    ) -> Result<(), ImapError> {
        let Some(last) = st.last_uid else {
            return Ok(());
        };
        if last == MAX_UID {
            return Ok(());
        }
        // Not "n:*": that always matches the newest message too (RFC 3501), which every nudge and every EXISTS
        // without a new mail then loaded again. A UID range with an upper bound matches only what is there.
        let items = gmail_body::meta_items(self.whole_below > 0);
        let rows = match c
            .uid_fetch(
                &format!("{}:{MAX_UID}", last + 1),
                &items,
                Duration::from_secs(120),
            )
            .await
        {
            Ok(r) => r,
            Err(e) if !e.is_fatal() => {
                self.log.warn(format!("[{}] {e}", self.name));
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        let mut metas: Vec<MetaRow> = rows.iter().filter_map(MetaRow::from_fetch).collect();
        metas.sort_by_key(|m| m.uid);
        for m in metas {
            if st.last_uid.is_some_and(|l| m.uid <= l) {
                continue;
            }
            if !m.is_own() {
                // A large mail needs a second fetch for its text parts, which can fail (connection reset, Gmail
                // UNAVAILABLE). last_uid then stays before this mail, so it is read again: soon, on the next new
                // mail or after a reconnect. After MAX_TRIES it is skipped, so one broken mail cannot hold back the
                // ones after it.
                match self.handle(c, &m, st.uid_validity).await {
                    Ok(()) => {
                        st.failures.remove(&m.uid);
                    }
                    Err(e) => {
                        // Nudges and new mails also run process_new: a try counts only once per RETRY_MS, so a short
                        // outage while the user waits for a code (and nudges) cannot use up all tries within seconds
                        let (tries0, at0) = st.failures.get(&m.uid).copied().unwrap_or((0, 0));
                        let now = crate::util::now_ms();
                        let tries = if now - at0 >= RETRY_MS {
                            tries0 + 1
                        } else {
                            tries0
                        };
                        if tries < MAX_TRIES {
                            st.failures
                                .insert(m.uid, (tries, if tries > tries0 { now } else { at0 }));
                            self.log
                                .warn(t!("gmail.retry", name = self.name, message = e));
                            if st.retry_at.is_none() {
                                st.retry_at =
                                    Some(Instant::now() + Duration::from_millis(RETRY_MS as u64));
                            }
                            return if e.is_fatal() { Err(e) } else { Ok(()) };
                        }
                        st.failures.remove(&m.uid);
                        self.log
                            .warn(t!("gmail.skipped", name = self.name, message = e));
                        if e.is_fatal() {
                            st.last_uid = Some(m.uid);
                            return Err(e);
                        }
                    }
                }
            }
            st.last_uid = Some(m.uid);
        }
        Ok(())
    }

    /// Small mails are fetched whole, large ones only their headers and text parts.
    async fn handle<S: AsyncRead + AsyncWrite + Unpin>(
        &self,
        c: &mut Client<S>,
        m: &MetaRow,
        uid_validity: Option<u32>,
    ) -> Result<(), ImapError> {
        let mail = gmail_body::read_mail(c, m, self.whole_below).await?;
        let validity = uid_validity.map_or_else(|| "null".to_string(), |v| v.to_string());
        (self.on_message)(Message {
            source: "gmail",
            id: Some(format!("{validity}:{}:{}", m.uid, self.special_use)),
            from: mail.from,
            from_name: mail.from_name,
            subject: mail.subject,
            text: mail.text,
            received_at: Some(
                m.internal_date
                    .or(mail.date)
                    .unwrap_or_else(crate::util::now_ms),
            ),
            auth_results: mail.auth_results,
            spam: self.special_use == "\\Junk",
            extracted: None,
        });
        Ok(())
    }
}

async fn sleep_until_opt(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}
