//! Blocking HTTP over ureq with rustls (ring) and the Mozilla root certificates (webpki-roots).
//!
//! One [`Http`] (one connection pool) per user: the sync engine keeps one for its lifetime, so the mail poll during
//! a burst and the PC long poll reuse their connections instead of a new TLS handshake every few seconds.

use std::time::Duration;

use serde_json::Value;

/// A request that did not end with a 2xx answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HttpError {
    /// The server answered with this status; `body` is the start of its answer.
    Status { status: u16, body: String },
    /// No answer (DNS, connection, TLS, timeout) or an answer that could not be read.
    Io(String),
}

impl HttpError {
    pub fn status(&self) -> Option<u16> {
        match self {
            HttpError::Status { status, .. } => Some(*status),
            HttpError::Io(_) => None,
        }
    }
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HttpError::Status { status, body } => write!(f, "HTTP {status} {body}"),
            HttpError::Io(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for HttpError {}

impl From<ureq::Error> for HttpError {
    fn from(e: ureq::Error) -> Self {
        HttpError::Io(e.to_string())
    }
}

/// Timeouts of one request, as HttpURLConnection's: connect, and the longest silence while reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timeouts {
    pub connect: Duration,
    pub read: Duration,
}

impl Timeouts {
    pub const fn ms(connect: u64, read: u64) -> Self {
        Timeouts {
            connect: Duration::from_millis(connect),
            read: Duration::from_millis(read),
        }
    }
}

/// Largest answer read (a Gmail message in `format=full` carries its text parts, never attachments).
const MAX_BODY: u64 = 8 * 1024 * 1024;

/// A connection pool and the request helpers.
#[derive(Clone, Debug)]
pub struct Http {
    agent: ureq::Agent,
}

impl Default for Http {
    fn default() -> Self {
        Http::new()
    }
}

impl Http {
    pub fn new() -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            // Non-2xx answers are read like any other: the body says what went wrong
            .http_status_as_error(false)
            .user_agent("Codehop-Android")
            .max_idle_connections_per_host(2)
            .build()
            .into();
        Http { agent }
    }

    /// GET with a bearer token; the answer's body as text.
    pub fn get(
        &self,
        url: &str,
        token: &str,
        headers: &[(&str, &str)],
        t: Timeouts,
    ) -> Result<String, HttpError> {
        let mut req = self
            .agent
            .get(url)
            .config()
            .timeout_connect(Some(t.connect))
            .timeout_per_read(Some(t.read))
            .build()
            .header("Authorization", &format!("Bearer {token}"))
            .header("Accept", "application/json");
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        read(req.call()?)
    }

    /// GET with a bearer token; the answer parsed as JSON.
    pub fn get_json(
        &self,
        url: &str,
        token: &str,
        headers: &[(&str, &str)],
        t: Timeouts,
    ) -> Result<Value, HttpError> {
        let text = self.get(url, token, headers, t)?;
        serde_json::from_str(&text).map_err(|e| HttpError::Io(format!("invalid JSON: {e}")))
    }

    /// POST with a bearer token and a JSON body (empty body for `None`); the answer's body as text.
    pub fn post(
        &self,
        url: &str,
        token: &str,
        json: Option<&Value>,
        t: Timeouts,
    ) -> Result<String, HttpError> {
        let req = self
            .agent
            .post(url)
            .config()
            .timeout_connect(Some(t.connect))
            .timeout_per_read(Some(t.read))
            .build()
            .header("Authorization", &format!("Bearer {token}"))
            .header("Accept", "application/json");
        let resp = match json {
            Some(v) => req
                .header("Content-Type", "application/json; charset=utf-8")
                .send(v.to_string())?,
            None => req.send_empty()?,
        };
        read(resp)
    }
}

fn read(mut resp: ureq::http::Response<ureq::Body>) -> Result<String, HttpError> {
    let status = resp.status().as_u16();
    let body = resp
        .body_mut()
        .with_config()
        .limit(MAX_BODY)
        .read_to_string();
    if !(200..300).contains(&status) {
        let body = body.unwrap_or_default();
        return Err(HttpError::Status {
            status,
            body: body.chars().take(200).collect(),
        });
    }
    Ok(body?)
}

/// `URLEncoder.encode(s, "UTF-8")`: form encoding as the Kotlin clients used it (space as `+`).
pub fn enc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'-' | b'*' | b'_' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// `Uri.encode(s)`: percent-encoding for one path segment (unreserved characters kept).
pub fn enc_path(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'a'..=b'z'
            | b'A'..=b'Z'
            | b'0'..=b'9'
            | b'.'
            | b'-'
            | b'_'
            | b'~'
            | b'!'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn form_encoding_matches_url_encoder() {
        assert_eq!(enc("after:1764795612"), "after%3A1764795612");
        assert_eq!(
            enc("receivedDateTime ge 2026-12-04T10:00:00.000Z"),
            "receivedDateTime+ge+2026-12-04T10%3A00%3A00.000Z"
        );
        assert_eq!(enc("a*b_c.d-e"), "a*b_c.d-e");
        assert_eq!(enc("ü"), "%C3%BC");
    }

    #[test]
    fn path_encoding_matches_android_uri() {
        assert_eq!(enc_path("6f1c2a7e-3b0d"), "6f1c2a7e-3b0d");
        assert_eq!(enc_path("a/b c"), "a%2Fb%20c");
    }
}
