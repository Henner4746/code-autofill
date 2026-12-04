//! Gmail REST API (read only, scope gmail.readonly) and Microsoft Graph (Outlook.com, read only, scope Mail.Read).
//!
//! Requests only; turning the JSON into a [`Message`] is `codehop_core::mail`.

use codehop_core::Message;
use codehop_core::mail::{GmailMessage, from_gmail, from_graph, gmail_history};

use crate::http::{Http, HttpError, Timeouts, enc};

/// Timeouts of every mail request (as the Kotlin clients had them).
const MAIL_TIMEOUTS: Timeouts = Timeouts::ms(10_000, 20_000);

/// At most this many new Gmail mails are fetched per poll (same as the search's `maxResults`).
pub const MAX_NEW_MAILS: usize = 15;

/// At most this many history pages are read per poll.
const MAX_HISTORY_PAGES: usize = 3;

/// Where the APIs are; the tests point them at a local server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoints {
    /// `https://gmail.googleapis.com/gmail/v1/users/me`
    pub gmail: String,
    /// `https://graph.microsoft.com/v1.0/me/mailFolders`
    pub graph: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Endpoints {
            gmail: "https://gmail.googleapis.com/gmail/v1/users/me".into(),
            graph: "https://graph.microsoft.com/v1.0/me/mailFolders".into(),
        }
    }
}

/// New message ids since a history id, oldest first, and the history id to continue from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    pub ids: Vec<String>,
    pub history_id: Option<String>,
}

pub struct Gmail<'a> {
    pub http: &'a Http,
    pub base: &'a str,
    pub token: &'a str,
}

impl Gmail<'_> {
    fn get(&self, url: &str) -> Result<serde_json::Value, HttpError> {
        self.http.get_json(url, self.token, &[], MAIL_TIMEOUTS)
    }

    /// Ids of mails received since `since_ms` in all folders, spam included (at most 15).
    pub fn new_message_ids(&self, since_ms: i64) -> Result<Vec<String>, HttpError> {
        let q = enc(&format!("after:{}", since_ms.div_euclid(1000)));
        let o = self.get(&format!(
            "{}/messages?q={q}&includeSpamTrash=true&maxResults={MAX_NEW_MAILS}&fields=messages(id)",
            self.base
        ))?;
        Ok(o.get("messages")
            .and_then(|m| m.as_array())
            .map(|list| {
                list.iter()
                    .filter_map(|m| m.get("id").and_then(|i| i.as_str()).map(str::to_string))
                    .collect()
            })
            .unwrap_or_default())
    }

    /// A whole message (`format=full`), normalised; `skip` for mail the user sent and drafts.
    pub fn message(&self, id: &str, now_ms: i64) -> Result<GmailMessage, HttpError> {
        let o = self.get(&format!("{}/messages/{}?format=full", self.base, enc(id)))?;
        Ok(from_gmail(&o, now_ms))
    }

    /// The current position in the mailbox history, to continue from with [`Gmail::history`].
    pub fn current_history_id(&self) -> Result<String, HttpError> {
        let o = self.get(&format!("{}/profile?fields=historyId", self.base))?;
        match o.get("historyId") {
            Some(serde_json::Value::String(s)) if !s.is_empty() => Ok(s.clone()),
            Some(serde_json::Value::Number(n)) => Ok(n.to_string()),
            _ => Err(HttpError::Io("profile without historyId".into())),
        }
    }

    /// Mails added since `start` (all labels, spam included). Only new mail is returned, so a poll with nothing new
    /// is one tiny request. Fails with status 404 when the id is too old; then search with
    /// [`Gmail::new_message_ids`] and start over from [`Gmail::current_history_id`].
    pub fn history(&self, start: &str) -> Result<History, HttpError> {
        let mut ids: Vec<String> = Vec::new();
        let mut history_id = None;
        let mut page: Option<String> = None;
        for _ in 0..MAX_HISTORY_PAGES {
            let mut url = format!(
                "{}/history?startHistoryId={}&historyTypes=messageAdded&fields={}",
                self.base,
                enc(start),
                enc("history(messagesAdded(message(id))),historyId,nextPageToken")
            );
            if let Some(p) = &page {
                url.push_str("&pageToken=");
                url.push_str(&enc(p));
            }
            let o = self.get(&url)?;
            let parsed = gmail_history(&o);
            for id in parsed.ids {
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
            history_id = parsed.history_id.or(history_id);
            page = o
                .get("nextPageToken")
                .and_then(|p| p.as_str())
                .filter(|p| !p.is_empty())
                .map(str::to_string);
            if page.is_none() {
                break;
            }
        }
        Ok(History { ids, history_id })
    }
}

pub struct Graph<'a> {
    pub http: &'a Http,
    pub base: &'a str,
    pub token: &'a str,
}

impl Graph<'_> {
    /// Mails received since `since_ms` in the inbox and the junk folder (at most 10 each, newest first); those
    /// from the junk folder are marked as spam.
    pub fn new_messages(&self, since_ms: i64, now_ms: i64) -> Result<Vec<Message>, HttpError> {
        let since = iso_utc(since_ms);
        let mut out = Vec::new();
        for folder in ["inbox", "junkemail"] {
            let url = format!(
                "{}/{folder}/messages?$filter={}&$orderby={}&$top=10&$select=id,subject,from,receivedDateTime,body,internetMessageHeaders",
                self.base,
                enc(&format!("receivedDateTime ge {since}")),
                enc("receivedDateTime desc"),
            );
            let o = self.http.get_json(
                &url,
                self.token,
                &[("Prefer", "outlook.body-content-type=\"text\"")],
                MAIL_TIMEOUTS,
            )?;
            let Some(list) = o.get("value").and_then(|v| v.as_array()) else {
                continue;
            };
            for m in list {
                out.push(from_graph(m, folder == "junkemail", now_ms));
            }
        }
        Ok(out)
    }
}

/// Epoch milliseconds as ISO 8601 in UTC with milliseconds ("2026-12-04T10:00:00.000Z").
pub fn iso_utc(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    let rem = ms.rem_euclid(86_400_000);
    // civil_from_days (Howard Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        rem / 3_600_000,
        rem / 60_000 % 60,
        rem / 1000 % 60,
        rem % 1000
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use codehop_core::mail::parse_rfc3339_ms;

    #[test]
    fn iso_time_round_trips() {
        assert_eq!(iso_utc(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso_utc(1_764_795_612_345), "2025-12-03T21:00:12.345Z");
        for t in [
            951_782_400_000_i64,
            1_709_164_800_123,
            4_102_444_799_999,
            1_800_000_000_000,
        ] {
            assert_eq!(parse_rfc3339_ms(&iso_utc(t)), Some(t), "{t}");
        }
    }
}
