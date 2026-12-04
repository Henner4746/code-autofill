//! Mail and SMS normalised to one [`Message`]: from raw RFC 822 bytes (what the companion gets over IMAP), from a
//! Gmail API message (`format=full`) and from a Microsoft Graph message, plus HTML to text.
//!
//! Ports `handle()` of `companion/src/sources/gmail.js`, the parsers of `extension/lib/mail.js` and of
//! `MailClients.kt`, and the Outlook mapping of `companion/src/sources/outlook.js`. Choices where they differed:
//! - Sender addresses are lower-cased everywhere (the extension did; the companion and the app kept the case).
//!   Every decision lower-cases them anyway; the stored "from" is now the same for all sources.
//! - A missing display name stays empty (the extension and the companion); the app showed the address twice.
//! - Gmail: parts with a file name are skipped and MIME types are compared case-insensitively (the extension; the
//!   app read attachments named `*.txt` as text).
//! - Graph: `bodyPreview` is used when `body` is empty and `contentType` is compared case-insensitively (the
//!   extension); `internetMessageHeaders`, when the request selected them, give the Authentication-Results (the
//!   app; the extension fetched them separately, see [`auth_results_from_headers`]).
//! - HTML is converted by one small converter (below) instead of html-to-text (companion) and two regex chains
//!   (extension, app). Like html-to-text, source line breaks are spaces and block elements make the lines; like
//!   the extension and the app, link targets and image text are left out, so digits in a URL never become a code.

use mail_parser::{HeaderValue, MessageParser, PartType};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Source;
use crate::js;

/// A message as the code detection needs it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Message {
    pub source: Source,
    /// Identifies the message at its source (Gmail/Graph id, IMAP "uidValidity:uid:folder", the SMS id); may be
    /// empty. Used for the dedupe key.
    pub id: String,
    /// Sender address (lower case) or SMS sender.
    pub from: String,
    /// Display name of the sender; anyone can set it, so it never picks a service.
    pub from_name: String,
    pub subject: String,
    /// The body as text.
    pub text: String,
    /// When the message arrived, epoch milliseconds.
    pub received_at: i64,
    /// All Authentication-Results headers, topmost first (only the topmost one was written by the user's
    /// provider).
    pub auth_results: Vec<String>,
    /// From the spam / junk folder.
    pub spam: bool,
}

impl Message {
    /// An SMS.
    pub fn sms(id: &str, from: &str, text: &str, received_at: i64) -> Message {
        Message {
            source: Source::Sms,
            id: id.into(),
            from: from.into(),
            text: text.into(),
            received_at,
            ..Message::default()
        }
    }

    /// The text a code is searched in: subject and body joined by a line break.
    pub fn full_text(&self) -> String {
        crate::policy::message_text(&self.subject, &self.text)
    }
}

// ---------------------------------------------------------------------------------------------- RFC 822

/// RFC 5322 unfolding: a line break followed by a blank or tab is removed.
fn unfold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' || c == '\n' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            continue;
        }
        out.push(c);
    }
    out.trim().to_string()
}

/// A normalised message and what the normaliser knows about it beyond [`Message`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    pub message: Message,
    /// The text is the conversion of an HTML part: there was no text/plain part with text. The companion loads
    /// the HTML alternatives of a large mail in a second fetch only then (`gmail-body.js`).
    pub text_from_html: bool,
    /// Gmail: the user sent it, or it is a draft (always false for the other sources).
    pub skip: bool,
}

/// Line breaks as Node's mailparser and the extension hand them on: `\r\n` and a lone `\r` become `\n`.
fn unify_line_breaks(s: String) -> String {
    if !s.contains('\r') {
        return s;
    }
    s.replace("\r\n", "\n").replace('\r', "\n")
}

/// mail-parser 0.11 subtracts below zero (a panic in debug builds, a stray "-" in release builds) when a
/// quoted-printable part ends with a soft line break right before its boundary ("=" CRLF "--boundary"). An empty
/// line is put between them: the soft break then joins an empty line, whose line break belongs to the boundary,
/// so the decoded text is the same (Node's mailparser gives it for the original). Only messages that use
/// quoted-printable at all are touched; anything else is returned as it is.
fn guard_soft_breaks(raw: &[u8]) -> std::borrow::Cow<'_, [u8]> {
    const QP: &[u8] = b"quoted-printable";
    let uses_qp = raw.windows(QP.len()).any(|w| w.eq_ignore_ascii_case(QP));
    // Positions right after the line break of a line that ends in '=' (plus blanks) and is followed by "--"
    let mut inserts: Vec<(usize, bool)> = Vec::new();
    if uses_qp {
        for (i, w) in raw.windows(3).enumerate() {
            if w[0] != b'\n' || w[1] != b'-' || w[2] != b'-' {
                continue;
            }
            let crlf = i > 0 && raw[i - 1] == b'\r';
            let mut j = if crlf { i - 1 } else { i };
            while j > 0 && matches!(raw[j - 1], b' ' | b'\t') {
                j -= 1;
            }
            if j > 0 && raw[j - 1] == b'=' {
                inserts.push((i + 1, crlf));
            }
        }
    }
    if inserts.is_empty() {
        return std::borrow::Cow::Borrowed(raw);
    }
    let mut out = Vec::with_capacity(raw.len() + inserts.len() * 2);
    let mut from = 0;
    for (at, crlf) in inserts {
        out.extend_from_slice(&raw[from..at]);
        out.extend_from_slice(if crlf { b"\r\n" } else { b"\n" });
        from = at;
    }
    out.extend_from_slice(&raw[from..]);
    std::borrow::Cow::Owned(out)
}

/// A raw RFC 822 message (as IMAP delivers it) as a [`Message`]. The text/plain parts are the text; only when
/// there are none (or they are empty) the HTML parts are converted. `internal_date` is the server's arrival time
/// (IMAP INTERNALDATE); without it the Date header is used, without that `now_ms`.
pub fn from_rfc822(
    raw: &[u8],
    source: Source,
    id: &str,
    internal_date: Option<i64>,
    spam: bool,
    now_ms: i64,
) -> Message {
    parse_rfc822(raw, source, id, internal_date, spam, now_ms).message
}

/// [`from_rfc822`], also saying whether the text came from HTML.
pub fn parse_rfc822(
    raw: &[u8],
    source: Source,
    id: &str,
    internal_date: Option<i64>,
    spam: bool,
    now_ms: i64,
) -> Parsed {
    let mut msg = Message {
        source,
        id: id.into(),
        spam,
        received_at: internal_date.unwrap_or(0),
        ..Message::default()
    };
    let raw = guard_soft_breaks(raw);
    let Some(mail) = MessageParser::default().parse(raw.as_ref()) else {
        if msg.received_at == 0 {
            msg.received_at = now_ms;
        }
        return Parsed {
            message: msg,
            ..Parsed::default()
        };
    };
    if let Some(addr) = mail.from().and_then(|a| a.first()) {
        msg.from = addr.address().unwrap_or("").to_lowercase();
        msg.from_name = addr.name().unwrap_or("").to_string();
    }
    msg.subject = mail.subject().unwrap_or("").to_string();
    msg.auth_results = mail
        .header_values("Authentication-Results")
        .filter_map(|v| match v {
            HeaderValue::Text(t) => Some(unfold(t)),
            HeaderValue::TextList(l) => Some(unfold(&l.join(", "))),
            _ => None,
        })
        .collect();

    let plain: Vec<String> = mail
        .text_bodies()
        .filter_map(|p| match &p.body {
            PartType::Text(t) => Some(t.to_string()),
            _ => None,
        })
        .collect();
    let text = plain.join("\n");
    let mut text_from_html = false;
    msg.text = unify_line_breaks(if js::trim(&text).is_empty() {
        let html: Vec<String> = mail
            .html_bodies()
            .filter_map(|p| match &p.body {
                PartType::Html(h) => Some(h.to_string()),
                _ => None,
            })
            .collect();
        if html.is_empty() {
            text
        } else {
            text_from_html = true;
            html_to_text(&html.join("\n"))
        }
    } else {
        text
    });
    if msg.received_at == 0 {
        msg.received_at = mail
            .date()
            .map(|d| d.to_timestamp() * 1000)
            .filter(|&t| t != 0)
            .unwrap_or(now_ms);
    }
    Parsed {
        message: msg,
        text_from_html,
        skip: false,
    }
}

// ---------------------------------------------------------------------------------------------- Gmail API

/// A Gmail message and whether to skip it (it is one the user sent, or a draft).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GmailMessage {
    pub message: Message,
    pub skip: bool,
}

/// Gmail's base64url body data as UTF-8 (invalid sequences replaced); "" for data that is not base64.
pub fn b64url_to_utf8(data: &str) -> String {
    crate::b64::decode(data)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default()
}

/// "Name <a@b.de>" -> (name, lower-case address); without angle brackets the whole value is the address.
pub fn parse_address(v: &str) -> (String, String) {
    let s = js::trim(v);
    // ^(.*?)<([^>]+)>\s*$ : the first '<' that works, with no line break before it
    for (i, _) in s.match_indices('<') {
        if s[..i].chars().any(js::is_line_terminator) {
            break;
        }
        let rest = &s[i + 1..];
        let Some(close) = rest.find('>') else { break };
        if close == 0 || !rest[close + 1..].chars().all(js::is_space_char) {
            continue;
        }
        let name = js::trim(&s[..i]);
        let name = name.strip_prefix('"').unwrap_or(name);
        let name = name.strip_suffix('"').unwrap_or(name);
        return (name.to_string(), js::trim(&rest[..close]).to_lowercase());
    }
    (String::new(), s.to_lowercase())
}

fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

/// All Authentication-Results values, in message order (topmost first), from a list of `{"name", "value"}`
/// objects: Gmail's `payload.headers` and Graph's `internetMessageHeaders` have the same shape.
pub fn auth_results_from_headers(headers: &Value) -> Vec<String> {
    headers_named(headers, "authentication-results")
}

fn headers_named(headers: &Value, name: &str) -> Vec<String> {
    headers
        .as_array()
        .map(|list| {
            list.iter()
                .filter(|h| str_of(h, "name").to_lowercase() == name)
                .filter_map(|h| h.get("value").and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The body text and whether it was converted from HTML.
fn gmail_body(payload: &Value) -> (String, bool) {
    fn walk(p: &Value, plain: &mut Option<String>, html: &mut Option<String>) {
        let mime = str_of(p, "mimeType").to_lowercase();
        let data = p.get("body").map_or("", |b| str_of(b, "data"));
        if !data.is_empty() && str_of(p, "filename").is_empty() {
            if mime == "text/plain" && plain.as_deref().is_none_or(str::is_empty) {
                *plain = Some(b64url_to_utf8(data));
            } else if mime == "text/html" && html.as_deref().is_none_or(str::is_empty) {
                *html = Some(b64url_to_utf8(data));
            }
        }
        if let Some(parts) = p.get("parts").and_then(Value::as_array) {
            for part in parts {
                walk(part, plain, html);
            }
        }
    }
    let (mut plain, mut html) = (None, None);
    walk(payload, &mut plain, &mut html);
    match (plain.filter(|p| !p.is_empty()), html) {
        (Some(p), _) => (p, false),
        (None, Some(h)) => (html_to_text(&h), true),
        (None, None) => (String::new(), false),
    }
}

/// A Gmail API message (`users.messages.get`, `format=full`).
pub fn from_gmail(m: &Value, now_ms: i64) -> GmailMessage {
    let p = parse_gmail(m, now_ms);
    GmailMessage {
        message: p.message,
        skip: p.skip,
    }
}

/// [`from_gmail`], also saying whether the text came from HTML.
pub fn parse_gmail(m: &Value, now_ms: i64) -> Parsed {
    let payload = m.get("payload").unwrap_or(&Value::Null);
    let headers = payload.get("headers").unwrap_or(&Value::Null);
    let first = |n: &str| {
        headers_named(headers, n)
            .into_iter()
            .next()
            .unwrap_or_default()
    };
    let (from_name, from) = parse_address(&first("from"));
    let labels: Vec<&str> = m
        .get("labelIds")
        .and_then(Value::as_array)
        .map(|l| l.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let (text, mut text_from_html) = gmail_body(payload);
    let text = if text.is_empty() {
        text_from_html = false;
        str_of(m, "snippet").to_string()
    } else {
        text
    };
    let received_at = match m.get("internalDate") {
        Some(Value::String(s)) => s.trim().parse::<f64>().ok(),
        Some(Value::Number(n)) => n.as_f64(),
        _ => None,
    }
    .filter(|t| t.is_finite() && *t != 0.0)
    .map_or(now_ms, |t| t as i64);
    Parsed {
        message: Message {
            source: Source::Gmail,
            id: str_of(m, "id").to_string(),
            from,
            from_name,
            subject: first("subject"),
            text: unify_line_breaks(text),
            received_at,
            auth_results: headers_named(headers, "authentication-results"), // order as in the header: topmost first
            spam: labels.contains(&"SPAM"),
        },
        text_from_html,
        skip: labels.contains(&"SENT") || labels.contains(&"DRAFT"),
    }
}

/// New message ids from a Gmail `users.history.list` answer and the history id to continue from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GmailHistory {
    /// Added messages, oldest first, without duplicates and without sent mail or drafts.
    pub ids: Vec<String>,
    pub history_id: Option<String>,
}

/// Reads a Gmail history page (`historyTypes=messageAdded`).
pub fn gmail_history(r: &Value) -> GmailHistory {
    let mut ids: Vec<String> = Vec::new();
    for h in r
        .get("history")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        for a in h
            .get("messagesAdded")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(message) = a.get("message") else {
                continue;
            };
            let labels = message.get("labelIds").and_then(Value::as_array);
            if labels.is_some_and(|l| l.iter().any(|x| x == "SENT" || x == "DRAFT")) {
                continue;
            }
            let id = str_of(message, "id");
            if !id.is_empty() && !ids.iter().any(|x| x == id) {
                ids.push(id.to_string());
            }
        }
    }
    let history_id = match r.get("historyId") {
        Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    };
    GmailHistory { ids, history_id }
}

// ---------------------------------------------------------------------------------------------- Graph

/// A Microsoft Graph message (`id, subject, from, receivedDateTime, body`, optionally
/// `internetMessageHeaders`). `spam`: it was listed from the Junk Email folder.
pub fn from_graph(m: &Value, spam: bool, now_ms: i64) -> Message {
    parse_graph(m, spam, now_ms).message
}

/// [`from_graph`], also saying whether the text came from HTML.
pub fn parse_graph(m: &Value, spam: bool, now_ms: i64) -> Parsed {
    let addr = m
        .get("from")
        .and_then(|f| f.get("emailAddress"))
        .unwrap_or(&Value::Null);
    let body = m.get("body");
    let content = body.map_or("", |b| str_of(b, "content"));
    let mut text = if content.is_empty() {
        str_of(m, "bodyPreview").to_string()
    } else {
        content.to_string()
    };
    let text_from_html = !content.is_empty()
        && body.is_some_and(|b| str_of(b, "contentType").eq_ignore_ascii_case("html"));
    if body.is_some_and(|b| str_of(b, "contentType").eq_ignore_ascii_case("html")) {
        text = html_to_text(&text);
    }
    let message = Message {
        source: Source::Outlook,
        id: str_of(m, "id").to_string(),
        from: str_of(addr, "address").to_lowercase(),
        from_name: str_of(addr, "name").to_string(),
        subject: str_of(m, "subject").to_string(),
        text: unify_line_breaks(text),
        received_at: parse_rfc3339_ms(str_of(m, "receivedDateTime"))
            .filter(|&t| t != 0)
            .unwrap_or(now_ms),
        // Present only when the request selected them; missing for some mails Microsoft delivers internally
        auth_results: m
            .get("internetMessageHeaders")
            .map(auth_results_from_headers)
            .unwrap_or_default(),
        spam,
    };
    Parsed {
        message,
        text_from_html,
        skip: false,
    }
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// An ISO 8601 / RFC 3339 time as Graph writes it ("2026-12-04T10:00:00Z", "2026-12-04T10:00:00.1234567+01:00",
/// or a date alone) in epoch milliseconds. A time without an offset is read as UTC.
pub fn parse_rfc3339_ms(s: &str) -> Option<i64> {
    let s = s.trim();
    let b = s.as_bytes();
    let num = |from: usize, len: usize| -> Option<i64> {
        let part = s.get(from..from + len)?;
        part.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| part.parse().ok())?
    };
    let (year, month, day) = (num(0, 4)?, num(5, 2)?, num(8, 2)?);
    if b.get(4) != Some(&b'-')
        || b.get(7) != Some(&b'-')
        || !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
    {
        return None;
    }
    let mut ms = days_from_civil(year, month, day) * 86_400_000;
    if b.len() == 10 {
        return Some(ms);
    }
    if !matches!(b.get(10), Some(b'T' | b't' | b' ')) || b.get(13) != Some(&b':') {
        return None;
    }
    let (h, mi) = (num(11, 2)?, num(14, 2)?);
    let mut i = 16;
    let mut sec = 0;
    if b.get(i) == Some(&b':') {
        sec = num(17, 2)?;
        i = 19;
    }
    if h > 24 || mi > 59 || sec > 60 {
        return None;
    }
    ms += ((h * 60 + mi) * 60 + sec) * 1000;
    if b.get(i) == Some(&b'.') {
        i += 1;
        let digits = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
        if digits == 0 {
            return None;
        }
        let frac = &s[i..i + digits.min(3)];
        ms += frac.parse::<i64>().ok()? * 10i64.pow(3 - frac.len() as u32);
        i += digits;
    }
    match b.get(i) {
        None => Some(ms),
        Some(b'Z' | b'z') if i + 1 == b.len() => Some(ms),
        Some(&sign @ (b'+' | b'-')) if b.len() == i + 6 && b[i + 3] == b':' => {
            let off = num(i + 1, 2)? * 60 + num(i + 4, 2)?;
            Some(if sign == b'+' {
                ms - off * 60_000
            } else {
                ms + off * 60_000
            })
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------------- HTML

const LF: char = 0x0a as char;
const CR: char = 0x0d as char;

const SKIPPED: &[&str] = &["script", "style", "head", "title", "template", "noscript"];
/// Inline elements: as in html-to-text their tags add no space, so "<b>482913</b>." stays "482913." and
/// "<span>48</span><span>2913</span>" is "482913", as the reader sees it.
const INLINE: &[&str] = &[
    "a", "abbr", "acronym", "b", "bdi", "bdo", "big", "cite", "code", "data", "del", "dfn", "em",
    "font", "i", "ins", "kbd", "label", "mark", "nobr", "q", "s", "samp", "small", "span",
    "strike", "strong", "sub", "sup", "time", "tt", "u", "var", "wbr",
];
const BLOCKS: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "br",
    "center",
    "dd",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "li",
    "main",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "table",
    "tbody",
    "thead",
    "tfoot",
    "tr",
    "ul",
];

fn entity(name: &str) -> Option<&'static str> {
    Some(match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" | "ensp" | "emsp" | "thinsp" => " ",
        "shy" | "zwnj" | "zwj" | "lrm" | "rlm" => "",
        "auml" => "ä",
        "ouml" => "ö",
        "uuml" => "ü",
        "Auml" => "Ä",
        "Ouml" => "Ö",
        "Uuml" => "Ü",
        "szlig" => "ß",
        "eacute" => "é",
        "egrave" => "è",
        "ecirc" => "ê",
        "aacute" => "á",
        "agrave" => "à",
        "acirc" => "â",
        "oacute" => "ó",
        "ocirc" => "ô",
        "iacute" => "í",
        "uacute" => "ú",
        "ccedil" => "ç",
        "ntilde" => "ñ",
        "Eacute" => "É",
        "euro" => "€",
        "pound" => "£",
        "copy" => "©",
        "reg" => "®",
        "trade" => "™",
        "ndash" => "–",
        "mdash" => "—",
        "hellip" => "…",
        "laquo" => "«",
        "raquo" => "»",
        "lsquo" => "‘",
        "rsquo" => "’",
        "sbquo" => "‚",
        "ldquo" => "“",
        "rdquo" => "”",
        "bdquo" => "„",
        "bull" => "•",
        "middot" => "·",
        _ => return None,
    })
}

/// Decodes the entity at the start of `s` (which starts with '&'): (text, bytes consumed).
fn decode_entity(s: &str) -> Option<(String, usize)> {
    let end = s[1..].find(';')? + 1;
    if end > 12 {
        return None;
    }
    let body = &s[1..end];
    let text = if let Some(num) = body.strip_prefix('#') {
        let (digits, radix) = match num.strip_prefix(['x', 'X']) {
            Some(hex) => (hex, 16),
            None => (num, 10),
        };
        let n = u32::from_str_radix(digits, radix).ok()?;
        let c = char::from_u32(n).filter(|&c| c != '\0')?;
        if c == '\u{a0}' {
            " ".to_string()
        } else {
            c.to_string()
        }
    } else {
        entity(body)?.to_string()
    };
    Some((text, end + 1))
}

/// Turns the HTML of a mail into readable text: scripts, styles, the head and comments are dropped, block elements
/// and `<br>` end lines, inline elements (`<b>`, `<span>`, `<a>` ...) leave nothing, other tags become spaces,
/// entities are decoded, whitespace runs become one space, blank lines are removed.
pub fn html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let lower = html.to_ascii_lowercase();
    let mut i = 0;
    while i < html.len() {
        let rest = &html[i..];
        if rest.starts_with("<!--") {
            // Comments leave nothing, as in html-to-text ("123<!-- x -->456" is "123456")
            i += rest.find("-->").map_or(rest.len(), |e| e + 3);
            continue;
        }
        if let Some(after) = rest.strip_prefix('<') {
            let closing = after.starts_with('/');
            let name_src = if closing { &after[1..] } else { after };
            let starts_tag = name_src.starts_with(|c: char| c.is_ascii_alphabetic())
                || after.starts_with(['!', '?']);
            if let (true, Some(gt)) = (starts_tag, rest.find('>')) {
                let name: String = name_src
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric())
                    .collect::<String>()
                    .to_ascii_lowercase();
                i += gt + 1;
                if !closing && SKIPPED.contains(&name.as_str()) {
                    // Skip to the matching end tag
                    let end_tag = format!("</{name}");
                    match lower[i..].find(&end_tag) {
                        Some(e) => {
                            let close = lower[i + e..]
                                .find('>')
                                .map_or(html.len(), |g| i + e + g + 1);
                            i = close;
                        }
                        None => i = html.len(),
                    }
                } else if BLOCKS.contains(&name.as_str()) {
                    out.push(LF);
                } else if !INLINE.contains(&name.as_str()) {
                    out.push(' ');
                }
                continue;
            }
        }
        if rest.starts_with('&')
            && let Some((text, len)) = decode_entity(rest)
        {
            out.push_str(&text);
            i += len;
            continue;
        }
        let c = rest.chars().next().unwrap_or(' ');
        // Line breaks in the source are spaces; lines come from the tags
        out.push(if c == LF || c == CR { ' ' } else { c });
        i += c.len_utf8();
    }

    // Source whitespace is a space; lines come from the tags above
    let mut lines: Vec<String> = Vec::new();
    for line in out.split('\n') {
        let mut l = String::with_capacity(line.len());
        let mut space = false;
        for c in line.chars() {
            if c.is_whitespace() || c == '\u{a0}' {
                space = true;
            } else {
                if space && !l.is_empty() {
                    l.push(' ');
                }
                space = false;
                l.push(c);
            }
        }
        if !l.is_empty() {
            lines.push(l);
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const T0: i64 = 1_800_000_000_000;

    fn b64url(s: &str) -> String {
        crate::b64::encode_url(s.as_bytes())
    }

    fn gmail_msg() -> Value {
        json!({
            "id": "g1",
            "internalDate": "1700000000000",
            "labelIds": ["INBOX"],
            "snippet": "",
            "payload": {
                "mimeType": "multipart/alternative",
                "headers": [
                    { "name": "Authentication-Results", "value": "mx.google.com; dkim=pass header.i=@accountprotection.microsoft.com; dmarc=pass (p=REJECT) header.from=accountprotection.microsoft.com" },
                    { "name": "Authentication-Results", "value": "forged.example; dmarc=pass header.from=evil.example" },
                    { "name": "ARC-Authentication-Results", "value": "i=1; mx.google.com; dmarc=pass header.from=evil.example" },
                    { "name": "From", "value": "Microsoft-Kontoteam <account-security-noreply@AccountProtection.Microsoft.com>" },
                    { "name": "Subject", "value": "Sicherheitscode für das Microsoft-Konto" }
                ],
                "parts": [
                    { "mimeType": "text/plain", "body": { "data": b64url("Bitte verwenden Sie den folgenden Sicherheitscode: 482913\n\nDanke") } },
                    { "mimeType": "text/html", "body": { "data": b64url("<p>Sicherheitscode: <b>482913</b></p>") } }
                ]
            }
        })
    }

    #[test]
    fn gmail_message_is_split_into_its_parts() {
        let g = from_gmail(&gmail_msg(), T0);
        let m = &g.message;
        assert!(!g.skip);
        assert_eq!(m.source, Source::Gmail);
        assert_eq!(m.id, "g1");
        assert_eq!(
            m.from,
            "account-security-noreply@accountprotection.microsoft.com"
        );
        assert_eq!(m.from_name, "Microsoft-Kontoteam");
        assert_eq!(m.subject, "Sicherheitscode für das Microsoft-Konto");
        assert!(m.text.contains("482913"));
        assert!(!m.text.contains('<'));
        assert_eq!(m.auth_results.len(), 2);
        assert!(m.auth_results[0].starts_with("mx.google.com"));
        assert_eq!(m.received_at, 1_700_000_000_000);
        assert!(!m.spam);
    }

    #[test]
    fn gmail_only_html_becomes_text_without_tags() {
        let mut g = gmail_msg();
        g["payload"]["parts"] = json!([{ "mimeType": "text/html", "body": { "data": b64url("<html><style>.x{}</style><p>Dein Code lautet&nbsp;<b>771045</b></p></html>") } }]);
        assert_eq!(from_gmail(&g, T0).message.text, "Dein Code lautet 771045");
    }

    #[test]
    fn gmail_labels_attachments_snippet_and_dates() {
        let mut g = gmail_msg();
        g["labelIds"] = json!(["SPAM"]);
        g["internalDate"] = json!("x");
        let m = from_gmail(&g, T0);
        assert!(m.message.spam);
        assert_eq!(m.message.received_at, T0);
        g["labelIds"] = json!(["SENT"]);
        assert!(from_gmail(&g, T0).skip);
        g["payload"]["parts"] = json!([{ "mimeType": "TEXT/PLAIN", "filename": "code.txt", "body": { "data": b64url("Code 111111") } }]);
        g["snippet"] = json!("Snippet 222222");
        assert_eq!(from_gmail(&g, T0).message.text, "Snippet 222222");
        g["payload"]["parts"] =
            json!([{ "mimeType": "TEXT/PLAIN", "body": { "data": b64url("Code 333333") } }]);
        assert_eq!(from_gmail(&g, T0).message.text, "Code 333333");
        // Not a message at all: empty fields, no crash
        let empty = from_gmail(&json!({}), T0);
        assert_eq!(
            (empty.message.from.as_str(), empty.message.received_at),
            ("", T0)
        );
    }

    #[test]
    fn gmail_headers_are_read_in_order() {
        let top = "mx.google.com; dkim=pass header.i=@github.com; dmarc=pass (p=REJECT) header.from=github.com";
        let lower = "relay.example.net; dmarc=fail header.from=github.com";
        let msg = json!({
            "id": "m1", "internalDate": "1700000000000", "labelIds": ["INBOX"],
            "payload": { "mimeType": "text/plain", "headers": [
                { "name": "From", "value": "GitHub <noreply@github.com>" },
                { "name": "Subject", "value": "Your code" },
                { "name": "ARC-Authentication-Results", "value": "i=1; mx.google.com; dmarc=pass header.from=evil.example" },
                { "name": "Authentication-Results", "value": top },
                { "name": "authentication-results", "value": lower }
            ] }
        });
        let m = from_gmail(&msg, T0).message;
        assert_eq!(m.auth_results, [top, lower]);
        assert_eq!(m.from, "noreply@github.com");
        let domain = crate::origin::registrable(m.from.rsplit('@').next().unwrap());
        assert!(crate::mailauth::sender_verified(
            &m.auth_results,
            domain.as_deref()
        ));
    }

    #[test]
    fn gmail_history_page() {
        let r = json!({
            "historyId": "105",
            "history": [
                { "messagesAdded": [{ "message": { "id": "c", "labelIds": ["INBOX"] } }] },
                { "messagesAdded": [{ "message": { "id": "d", "labelIds": ["SENT"] } }] },
                { "messagesAdded": [{ "message": { "id": "e", "labelIds": ["SPAM"] } }, { "message": { "id": "c" } }] },
                { "messagesAdded": [{ "message": { "id": "f" } }] }
            ]
        });
        assert_eq!(
            gmail_history(&r),
            GmailHistory {
                ids: vec!["c".into(), "e".into(), "f".into()],
                history_id: Some("105".into())
            }
        );
        assert_eq!(gmail_history(&json!({})), GmailHistory::default());
    }

    #[test]
    fn graph_messages() {
        let inbox = json!({ "id": "o1", "subject": "Ihr Code", "receivedDateTime": "2026-12-04T10:00:00Z",
            "from": { "emailAddress": { "name": "Contoso", "address": "NoReply@Contoso.com" } },
            "body": { "contentType": "text", "content": "Code: 305118" } });
        let m = from_graph(&inbox, false, T0);
        assert_eq!(m.from, "noreply@contoso.com");
        assert_eq!(m.from_name, "Contoso");
        assert_eq!(m.text, "Code: 305118");
        assert_eq!(m.received_at, 1_796_378_400_000);
        assert!(!m.spam);
        assert!(m.auth_results.is_empty());

        let junk = json!({ "id": "o2", "subject": "x", "receivedDateTime": "bad",
            "from": { "emailAddress": { "address": "a@b.de" } },
            "body": { "contentType": "HTML", "content": "<p>Code <b>111222</b></p>" } });
        let m = from_graph(&junk, true, T0);
        assert!(m.spam);
        assert_eq!(m.text, "Code 111222");
        assert_eq!(m.received_at, T0);

        let top = "spf=pass (sender IP is 40.92.0.1) smtp.mailfrom=accountprotection.microsoft.com; dkim=pass (signature was verified) header.d=accountprotection.microsoft.com;dmarc=pass action=none header.from=accountprotection.microsoft.com;compauth=pass reason=100";
        let with_headers = json!({ "id": "g1", "receivedDateTime": "2026-12-04T10:00:00Z",
            "body": { "contentType": "text", "content": "Security code: 482913" },
            "internetMessageHeaders": [{ "name": "Received", "value": "from x" }, { "name": "Authentication-Results", "value": top }] });
        let m = from_graph(&with_headers, false, T0);
        assert_eq!(m.auth_results, [top]);
        assert!(crate::mailauth::sender_verified(
            &m.auth_results,
            Some("microsoft.com")
        ));
        // Without $select the property is missing: no headers, not a crash
        let bare = from_graph(
            &json!({ "id": "g2", "bodyPreview": "Preview 123456" }),
            false,
            T0,
        );
        assert!(bare.auth_results.is_empty());
        assert_eq!(bare.text, "Preview 123456");
    }

    #[test]
    fn rfc3339() {
        assert_eq!(parse_rfc3339_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_rfc3339_ms("2026-12-04T10:00:00Z"),
            Some(1_796_378_400_000)
        );
        assert_eq!(
            parse_rfc3339_ms("2026-12-04T10:00:00.1234567Z"),
            Some(1_796_378_400_123)
        );
        assert_eq!(
            parse_rfc3339_ms("2026-12-04T11:00:00+01:00"),
            Some(1_796_378_400_000)
        );
        assert_eq!(
            parse_rfc3339_ms("2026-12-04T09:30:00-00:30"),
            Some(1_796_378_400_000)
        );
        assert_eq!(parse_rfc3339_ms("2026-12-04"), Some(1_796_342_400_000));
        assert_eq!(
            parse_rfc3339_ms("2026-12-04T10:00"),
            Some(1_796_378_400_000)
        );
        for bad in [
            "",
            "x",
            "2026-13-01",
            "2026-12-04T10",
            "2026-12-04T10:00:00Q",
            "2026-12-04T10:00:00.",
        ] {
            assert_eq!(parse_rfc3339_ms(bad), None, "{bad}");
        }
    }

    #[test]
    fn addresses() {
        assert_eq!(
            parse_address("Name <A@B.de>"),
            ("Name".into(), "a@b.de".into())
        );
        assert_eq!(
            parse_address("\"Quoted, Name\" <a@b.de>  "),
            ("Quoted, Name".into(), "a@b.de".into())
        );
        assert_eq!(parse_address("a@B.de"), (String::new(), "a@b.de".into()));
        assert_eq!(parse_address("<a@b.de>"), (String::new(), "a@b.de".into()));
        assert_eq!(
            parse_address("x <> <a@b.de>"),
            ("x <>".into(), "a@b.de".into())
        );
        assert_eq!(parse_address(""), (String::new(), String::new()));
    }

    #[test]
    fn base64url_with_umlauts() {
        assert_eq!(
            b64url_to_utf8(&b64url("Bestätigungscode – äöü")),
            "Bestätigungscode – äöü"
        );
        assert_eq!(b64url_to_utf8("!!"), "");
    }

    #[test]
    fn html() {
        assert_eq!(html_to_text("<p>Code <b>111222</b></p>"), "Code 111222");
        assert_eq!(
            html_to_text("<div>Your code</div>\n<div>\n  <strong>482913</strong>\n</div>"),
            "Your code\n482913"
        );
        assert_eq!(
            html_to_text("Line one<br>Line&nbsp;two<br/><br />three"),
            "Line one\nLine two\nthree"
        );
        assert_eq!(
            html_to_text(
                "<head><title>123456</title></head><script>var x = 654321;</script>Code &#55;&#x38;9"
            ),
            "Code 789"
        );
        assert_eq!(
            html_to_text("a<!-- 999999 -->b &amp; &lt;c&gt; &unknown; &#xFFFFFFF; 1 < 2"),
            "ab & <c> &unknown; &#xFFFFFFF; 1 < 2"
        );
        assert_eq!(
            html_to_text("<a href=\"https://x.example/?c=777777\">Sign in</a>"),
            "Sign in"
        );
        assert_eq!(html_to_text(""), "");
        assert_eq!(
            html_to_text("<STYLE>p{}</STYLE><P>Bestätigungscode: 48&#8203;29</P>"),
            "Bestätigungscode: 48\u{200b}29"
        );
    }

    #[test]
    fn rfc822_text_part_preferred() {
        let raw = "Authentication-Results: mx.google.com;\r\n dkim=pass header.i=@github.com;\r\n dmarc=pass header.from=github.com\r\n\
authentication-results: relay.example; dmarc=fail header.from=github.com\r\n\
From: \"GitHub\" <NoReply@GitHub.com>\r\nSubject: =?UTF-8?Q?Dein_Best=C3=A4tigungscode?=\r\nDate: Fri, 04 Dec 2026 10:00:00 +0000\r\n\
MIME-Version: 1.0\r\nContent-Type: multipart/alternative; boundary=\"b\"\r\n\r\n\
--b\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nCode: 482913\r\n\
--b\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Code: <b>999999</b></p>\r\n--b--\r\n";
        let m = from_rfc822(raw.as_bytes(), Source::Gmail, "1:2:INBOX", None, false, T0);
        assert_eq!(m.from, "noreply@github.com");
        assert_eq!(m.from_name, "GitHub");
        assert_eq!(m.subject, "Dein Bestätigungscode");
        assert!(
            m.text.contains("482913") && !m.text.contains("999999"),
            "{}",
            m.text
        );
        assert_eq!(m.received_at, 1_796_378_400_000);
        assert_eq!(m.auth_results.len(), 2);
        assert!(m.auth_results[0].starts_with("mx.google.com;"));
        assert!(!m.auth_results[0].contains('\n'));
        assert!(crate::mailauth::sender_verified(
            &m.auth_results,
            Some("github.com")
        ));
        let at = from_rfc822(raw.as_bytes(), Source::Gmail, "x", Some(T0 - 5), true, T0);
        assert_eq!((at.received_at, at.spam), (T0 - 5, true));
    }

    #[test]
    fn rfc822_html_only_and_garbage() {
        let raw = "From: a@b.de\r\nSubject: Code\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<html><head><style>x</style></head><body><p>Ihr Code</p><p>771045</p></body></html>";
        let m = from_rfc822(raw.as_bytes(), Source::Gmail, "x", None, false, T0);
        assert_eq!(m.text, "Ihr Code\n771045");
        assert_eq!(m.received_at, T0);
        let g = from_rfc822(b"", Source::Gmail, "x", None, false, T0);
        assert_eq!(
            (g.from.as_str(), g.text.as_str(), g.received_at),
            ("", "", T0)
        );
    }

    #[test]
    fn html_inline_elements_add_no_space() {
        assert_eq!(
            html_to_text("<p>Dein Code: <b>482913</b>.</p>"),
            "Dein Code: 482913."
        );
        assert_eq!(
            html_to_text("<p>Code: <strong><span>482913</span></strong>, gültig 10 Minuten</p>"),
            "Code: 482913, gültig 10 Minuten"
        );
        assert_eq!(
            html_to_text("Code <span>48</span><span>2913</span>!"),
            "Code 482913!"
        );
        assert_eq!(
            html_to_text("<a href=\"https://x.example/\">Anmelden</a>."),
            "Anmelden."
        );
        assert_eq!(
            html_to_text("<table><tr><td>Code</td><td>482913</td></tr></table>"),
            "Code 482913"
        );
        assert_eq!(html_to_text("Code<img src=\"x.png\">482913"), "Code 482913");
        assert_eq!(html_to_text("123<!-- x -->456 <b>x</b> ."), "123456 x .");
        assert_eq!(html_to_text("a<script>1</script>b"), "ab");
    }

    #[test]
    fn line_breaks_are_unified() {
        let raw = "From: a@b.de\r\nSubject: Code\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nBestätigungscode: 739104\r\nGrüße\rEnde\r\n";
        let m = from_rfc822(raw.as_bytes(), Source::Gmail, "x", None, false, T0);
        assert_eq!(m.text, "Bestätigungscode: 739104\nGrüße\nEnde\n");
        let g = json!({ "id": "g", "payload": { "mimeType": "text/plain", "body": { "data": b64url("Code: 1\r\n2") } } });
        assert_eq!(from_gmail(&g, T0).message.text, "Code: 1\n2");
        let o =
            json!({ "id": "o", "body": { "contentType": "text", "content": "Code: 1\r\n2\r" } });
        assert_eq!(from_graph(&o, false, T0).text, "Code: 1\n2\n");
        // Extraction does not change: it unified line breaks itself
        let crlf = "Ihr Code\r\n\r\n482913\r\nGrüße";
        assert_eq!(
            crate::extract::extract_code_for_year(crlf, 2026),
            crate::extract::extract_code_for_year(&unify_line_breaks(crlf.into()), 2026)
        );
    }

    #[test]
    fn text_from_html_flag() {
        let plain = "From: a@b.de\r\nContent-Type: text/plain\r\n\r\nCode 1";
        assert!(
            !parse_rfc822(plain.as_bytes(), Source::Gmail, "x", None, false, T0).text_from_html
        );
        let html = "From: a@b.de\r\nContent-Type: text/html\r\n\r\n<p>Code 1</p>";
        let p = parse_rfc822(html.as_bytes(), Source::Gmail, "x", None, false, T0);
        assert!(p.text_from_html);
        assert_eq!(p.message.text, "Code 1");

        let mut g = gmail_msg();
        assert!(!parse_gmail(&g, T0).text_from_html);
        g["payload"]["parts"] = json!([{ "mimeType": "text/plain", "body": { "data": "" } }, { "mimeType": "text/html", "body": { "data": b64url("<p>Code 2</p>") } }]);
        let p = parse_gmail(&g, T0);
        assert!(p.text_from_html);
        assert_eq!(p.message.text, "Code 2");
        g["labelIds"] = json!(["DRAFT"]);
        assert!(parse_gmail(&g, T0).skip);
        g["payload"]["parts"] = json!([]);
        g["snippet"] = json!("Snippet 3");
        let p = parse_gmail(&g, T0);
        assert!(!p.text_from_html);
        assert_eq!(p.message.text, "Snippet 3");

        let o = json!({ "id": "o", "body": { "contentType": "html", "content": "<b>Code 4</b>" } });
        assert!(parse_graph(&o, false, T0).text_from_html);
        let o = json!({ "id": "o", "body": { "contentType": "text", "content": "Code 4" } });
        assert!(!parse_graph(&o, false, T0).text_from_html);
    }

    /// mail-parser 0.11 overflows on a quoted-printable soft line break right before the boundary (a panic in
    /// debug builds): the companion's fixture "empty text/plain next to HTML".
    #[test]
    fn quoted_printable_soft_break_before_boundary() {
        let raw = "From: Bank <alerts@bank.example>\r\nSubject: Code\r\nMIME-Version: 1.0\r\n\
Content-Type: multipart/alternative; boundary=\"alt-5\"\r\n\r\n\
--alt-5\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n=\r\n\
--alt-5\r\nContent-Type: text/html; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n\
<p>Dein Code: <b>482913</b>.</p>\r\n--alt-5--\r\n";
        let p = parse_rfc822(raw.as_bytes(), Source::Gmail, "x", None, false, T0);
        assert!(p.text_from_html);
        assert_eq!(p.message.text, "Dein Code: 482913.");
        // The same with LF line breaks and blanks after the '='
        let lf = raw
            .replace("=\r\n--alt-5", "=  \r\n--alt-5")
            .replace("\r\n", "\n");
        let p = parse_rfc822(lf.as_bytes(), Source::Gmail, "x", None, false, T0);
        assert_eq!(p.message.text, "Dein Code: 482913.");
        // A soft break after text keeps the text: "Code 1=" + boundary is "Code 1"
        let text = raw.replace(
            "\r\n=\r\n--alt-5\r\nContent-Type: text/html",
            "\r\nCode 482913=\r\n--alt-5\r\nContent-Type: text/html",
        );
        let p = parse_rfc822(text.as_bytes(), Source::Gmail, "x", None, false, T0);
        assert!(!p.text_from_html);
        assert_eq!(p.message.text, "Code 482913");
    }

    #[test]
    fn soft_break_guard_leaves_other_parts_alone() {
        // A base64 part ending in padding before the boundary, in a message that also uses quoted-printable
        let raw = "From: a@b.de\r\nContent-Type: multipart/mixed; boundary=\"m\"\r\n\r\n\
--m\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nCode: 4829=\r\n13\r\n\
--m\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\nQ29kZSAy\r\nPQ==\r\n--m--\r\n";
        let m = from_rfc822(raw.as_bytes(), Source::Gmail, "x", None, false, T0);
        assert_eq!(m.text, "Code: 482913\nCode 2=");
        // Without quoted-printable nothing is touched
        let plain = b"From: a@b.de\r\n\r\nx=\r\n--y";
        assert!(matches!(
            guard_soft_breaks(plain),
            std::borrow::Cow::Borrowed(_)
        ));
    }
}
