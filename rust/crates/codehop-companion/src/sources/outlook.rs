//! Outlook.com over Microsoft Graph (port of companion/src/sources/outlook.js).
//!
//! Polls Inbox and Junk Email regularly; after a nudge (code field opened in the browser) every few seconds for a
//! short while. Each poll first lists only id and receivedDateTime of the newest mails (a few hundred bytes); bodies
//! are loaded only when a mail in the list has not been seen yet, with a second list request that starts at the
//! oldest unseen mail. The first poll, with nothing seen yet, lists the bodies at once. Headers (for the sender
//! check) are loaded only for mails that contain a code.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;
use tokio::sync::{Notify, watch};

use super::msauth::{AuthError, TokenSource};
use super::{OnMessage, SharedStatus, Source, SourceStatus};
use crate::ingest::{self, Message};
use crate::log::Log;
use crate::t;
use crate::util::now_ms;

pub const GRAPH: &str = "https://graph.microsoft.com/v1.0";
const FOLDERS: [&str; 2] = ["inbox", "junkemail"];

#[derive(Clone)]
pub struct OutlookOptions {
    pub poll_seconds: f64,
    pub burst_seconds: f64,
    pub burst_interval_seconds: f64,
    pub on_message: OnMessage,
    pub log: Log,
    pub tokens: Arc<dyn TokenSource>,
    /// Microsoft Graph base URL (tests point it at a fake).
    pub graph: String,
}

struct Shared {
    status: SharedStatus,
    burst_until: Mutex<i64>,
    backoff_until: Mutex<i64>,
    running: std::sync::atomic::AtomicBool,
    poll_now: Notify,
    stop: watch::Sender<bool>,
}

/// The running Outlook source.
pub struct Outlook {
    shared: Arc<Shared>,
    burst_ms: i64,
}

impl Source for Outlook {
    fn nudge(&self) {
        if *self.shared.stop.borrow() {
            return;
        }
        let now = now_ms();
        let mut until = self.shared.burst_until.lock().unwrap();
        let was_fast = now < *until;
        *until = now + self.burst_ms;
        drop(until);
        if !was_fast
            && !self
                .shared
                .running
                .load(std::sync::atomic::Ordering::SeqCst)
        {
            self.shared.poll_now.notify_one();
        }
    }

    fn status(&self) -> Vec<SourceStatus> {
        vec![self.shared.status.lock().unwrap().clone()]
    }

    /// Ends the poll in flight (its requests are aborted, nothing more is handed on); no poll follows.
    fn stop(&self) {
        let _ = self.shared.stop.send(true);
    }
}

pub fn start_outlook(opts: OutlookOptions) -> Outlook {
    let (stop, stop_rx) = watch::channel(false);
    let shared = Arc::new(Shared {
        status: Arc::new(Mutex::new(SourceStatus::new("outlook"))),
        burst_until: Mutex::new(0),
        backoff_until: Mutex::new(0),
        running: std::sync::atomic::AtomicBool::new(false),
        poll_now: Notify::new(),
        stop,
    });
    let burst_ms = (opts.burst_seconds * 1000.0) as i64;
    let poller = Poller {
        http: super::msauth::http_client(),
        opts,
        shared: shared.clone(),
        since: now_ms() - 10 * 60 * 1000,
        seen: HashSet::new(),
    };
    tokio::spawn(poller.run(stop_rx));
    Outlook { shared, burst_ms }
}

struct Poller {
    http: reqwest::Client,
    opts: OutlookOptions,
    shared: Arc<Shared>,
    since: i64,
    seen: HashSet<String>,
}

/// A Graph request that failed.
enum PollError {
    Auth(AuthError),
    Other(String),
}

fn header_list(m: &Value, name: &str) -> Vec<String> {
    m.get("internetMessageHeaders")
        .and_then(Value::as_array)
        .map(|h| {
            h.iter()
                .filter(|x| {
                    x.get("name")
                        .and_then(Value::as_str)
                        .is_some_and(|n| n.eq_ignore_ascii_case(name))
                })
                .filter_map(|x| x.get("value").and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn retry_after(res: &reqwest::Response) -> i64 {
    res.headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|s| *s > 0.0)
        .unwrap_or(30.0) as i64
}

fn encode_component(s: &str) -> String {
    percent_encoding::utf8_percent_encode(s, URI_COMPONENT).to_string()
}

/// What `encodeURIComponent` leaves alone: A-Z a-z 0-9 - _ . ! ~ * ' ( )
const URI_COMPONENT: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

impl Poller {
    fn list_url(&self, folder: &str, from: i64, select: &str) -> String {
        let filter = encode_component(&format!(
            "receivedDateTime ge {}",
            crate::util::iso_millis(from)
        ));
        format!(
            "{}/me/mailFolders/{folder}/messages?$filter={filter}&$orderby=receivedDateTime%20desc&$top=15&$select={select}",
            self.opts.graph
        )
    }

    /// GET on Graph. 429/503 set the back-off from Retry-After and fail, as every other error status does.
    async fn graph_get(
        &self,
        token: &str,
        url: &str,
        prefer: Option<&str>,
    ) -> Result<Value, PollError> {
        let mut req = self.http.get(url).bearer_auth(token);
        if let Some(p) = prefer {
            req = req.header("prefer", p);
        }
        let res = req
            .send()
            .await
            .map_err(|e| PollError::Other(e.to_string()))?;
        let status = res.status().as_u16();
        if status == 429 || status == 503 {
            let wait = retry_after(&res);
            *self.shared.backoff_until.lock().unwrap() = now_ms() + wait * 1000;
            return Err(PollError::Other(t!(
                "outlook.throttled",
                status = status,
                seconds = wait
            )));
        }
        let bytes = res
            .bytes()
            .await
            .map_err(|e| PollError::Other(e.to_string()))?;
        if !(200..300).contains(&status) {
            let text: String = String::from_utf8_lossy(&bytes).chars().take(200).collect();
            return Err(PollError::Other(format!("Graph {status}: {text}")));
        }
        serde_json::from_slice(&bytes).map_err(|e| PollError::Other(e.to_string()))
    }

    /// The mails of a folder this instance has not handed on yet, newest first, with from, subject and body.
    async fn poll_folder(
        &self,
        token: &str,
        folder: &'static str,
    ) -> Result<Vec<(Value, &'static str)>, PollError> {
        let mut from = self.since;
        // With nothing seen yet (first poll) every mail is new: one request with the bodies, as the ids would not help
        if !self.seen.is_empty() {
            let ids = self
                .graph_get(
                    token,
                    &self.list_url(folder, self.since, "id,receivedDateTime"),
                    None,
                )
                .await?;
            let unseen: Vec<&Value> = ids
                .get("value")
                .and_then(Value::as_array)
                .map(|v| {
                    v.iter()
                        .filter(|m| {
                            !self
                                .seen
                                .contains(m.get("id").and_then(Value::as_str).unwrap_or(""))
                        })
                        .collect()
                })
                .unwrap_or_default();
            if unseen.is_empty() {
                return Ok(Vec::new());
            }
            // Unseen mails are nearly always the newest: list again from the oldest of them, now with the bodies
            let oldest = unseen
                .iter()
                .filter_map(|m| m.get("receivedDateTime").and_then(Value::as_str))
                .filter_map(crate::util::parse_date_ms)
                .min();
            if let Some(o) = oldest {
                if o > self.since {
                    from = o;
                }
            }
        }
        let data = self
            .graph_get(
                token,
                &self.list_url(folder, from, "id,from,subject,body,receivedDateTime"),
                Some("outlook.body-content-type=\"text\""),
            )
            .await?;
        Ok(data
            .get("value")
            .and_then(Value::as_array)
            .map(|v| {
                v.iter()
                    .filter(|m| {
                        !self
                            .seen
                            .contains(m.get("id").and_then(Value::as_str).unwrap_or(""))
                    })
                    .map(|m| (m.clone(), folder))
                    .collect()
            })
            .unwrap_or_default())
    }

    async fn headers(&self, token: &str, id: &str) -> Result<Option<Value>, String> {
        let url = format!(
            "{}/me/messages/{}?$select=internetMessageHeaders",
            self.opts.graph,
            encode_component(id)
        );
        let res = self
            .http
            .get(url)
            .bearer_auth(token)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let status = res.status().as_u16();
        if status == 429 || status == 503 {
            *self.shared.backoff_until.lock().unwrap() = now_ms() + retry_after(&res) * 1000;
        }
        if !(200..300).contains(&status) {
            return Ok(None);
        }
        let bytes = res.bytes().await.map_err(|e| e.to_string())?;
        Ok(serde_json::from_slice(&bytes).ok())
    }

    async fn poll(&mut self) {
        if now_ms() < *self.shared.backoff_until.lock().unwrap() {
            return;
        }
        match self.poll_inner().await {
            Ok(()) => {
                let fast = now_ms() < *self.shared.burst_until.lock().unwrap();
                let mut st = self.shared.status.lock().unwrap();
                st.state = t!(if fast { "state.fast" } else { "state.ready" });
                st.error = None;
            }
            Err(e) => {
                let msg = match e {
                    PollError::Auth(a) if a.needs_login => t!("outlook.loginExpired"),
                    PollError::Auth(a) => a.message,
                    PollError::Other(m) => m,
                };
                {
                    let mut st = self.shared.status.lock().unwrap();
                    st.state = t!("state.error");
                    st.error = Some(msg.clone());
                }
                self.opts.log.warn(format!("[outlook] {msg}"));
            }
        }
    }

    async fn poll_inner(&mut self) -> Result<(), PollError> {
        let token = self
            .opts
            .tokens
            .access_token()
            .await
            .map_err(PollError::Auth)?;
        let poll_start = now_ms() - 60_000; // 1 min overlap against clock skew
        let (inbox, junk) = tokio::join!(
            self.poll_folder(&token, FOLDERS[0]),
            self.poll_folder(&token, FOLDERS[1])
        );
        let mut msgs = inbox?;
        msgs.extend(junk?);
        msgs.reverse();
        for (m, folder) in msgs {
            let id = m
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if self.seen.contains(&id) {
                continue;
            }
            self.seen.insert(id.clone());
            let from = m.get("from").and_then(|f| f.get("emailAddress"));
            let s = |v: Option<&Value>, k: &str| {
                v.and_then(|x| x.get(k))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string()
            };
            let mut msg = Message {
                source: "outlook",
                id: Some(id.clone()),
                from: s(from, "address"),
                from_name: s(from, "name"),
                subject: s(Some(&m), "subject"),
                text: s(m.get("body"), "content"),
                received_at: Some(
                    m.get("receivedDateTime")
                        .and_then(Value::as_str)
                        .and_then(crate::util::parse_date_ms)
                        .unwrap_or_else(now_ms),
                ),
                auth_results: Vec::new(),
                spam: folder == "junkemail",
                extracted: None,
            };
            // Headers (for the sender authenticity check) are fetched only for mails that contain a code at all.
            // ingest() reuses this result instead of searching the same text a second time.
            let text = ingest::message_text(&msg);
            let found = ingest::extract(&text);
            let has_code = found.is_some();
            msg.extracted = Some((text, found));
            if has_code {
                match self.headers(&token, &id).await {
                    Ok(Some(h)) => msg.auth_results = header_list(&h, "authentication-results"),
                    Ok(None) => {}
                    Err(e) => self
                        .opts
                        .log
                        .warn(format!("{} {e}", t!("outlook.headersError"))),
                }
            }
            (self.opts.on_message)(msg);
        }
        if self.seen.len() > 1000 {
            self.seen.clear();
        }
        self.since = self.since.max(poll_start);
        Ok(())
    }

    async fn run(mut self, mut stop: watch::Receiver<bool>) {
        loop {
            self.shared
                .running
                .store(true, std::sync::atomic::Ordering::SeqCst);
            tokio::select! {
                _ = self.poll() => {}
                _ = crate::server::stopped(&mut stop) => return,
            }
            self.shared
                .running
                .store(false, std::sync::atomic::Ordering::SeqCst);
            let fast = now_ms() < *self.shared.burst_until.lock().unwrap();
            let secs = if fast {
                self.opts.burst_interval_seconds
            } else {
                self.opts.poll_seconds
            };
            let delay = Duration::from_secs_f64(secs.max(0.0));
            tokio::select! {
                _ = tokio::time::sleep(delay) => {}
                _ = self.shared.poll_now.notified() => {}
                _ = crate::server::stopped(&mut stop) => return,
            }
        }
    }
}
