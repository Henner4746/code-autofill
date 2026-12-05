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
//! - RFC 822 (the companion's IMAP mail) assembles the text the way the companion's mailparser did: text/plain
//!   and message/delivery-status parts that are not attachments (a file name alone does not make one), an inline
//!   text/html part outside a multipart/alternative converted when the mail also has a text part, and inline
//!   embedded messages (message/rfc822, not transfer-encoded) with their From/Subject/Date/To/Cc/Bcc lines in front;
//!   an attached message is left out. text/plain with `format=flowed` is unwrapped as RFC 3676 says
//!   ([`decode_flowed`]). Charsets beyond mail-parser's built-in ones (Shift_JIS, EUC-KR, GBK, Big5 ...) need the
//!   `full-encoding` feature, which only the companion turns on (the WebAssembly and Android builds stay small).

use mail_parser::{
    Address, Encoding, HeaderValue, Message as Mail, MessageParser, MessagePart, MimeHeaders,
    PartType,
};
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

/// The body part types that count as text (mailparser's `textTypes`).
const TEXT_TYPES: [&str; 3] = ["text/plain", "text/html", "message/delivery-status"];

/// The MIME type of a part in lower case; a part without one is text/plain (RFC 2045), as in mail-parser.
fn mime_type(part: &MessagePart<'_>) -> String {
    match part.content_type() {
        Some(ct) => match ct.subtype() {
            Some(sub) => format!("{}/{sub}", ct.ctype()).to_ascii_lowercase(),
            None => ct.ctype().to_ascii_lowercase(),
        },
        None => "text/plain".into(),
    }
}

/// A part without a Content-Disposition or with "inline" (any other disposition is an attachment).
fn is_inline(part: &MessagePart<'_>) -> bool {
    part.content_disposition()
        .is_none_or(|d| d.ctype().eq_ignore_ascii_case("inline"))
}

/// A leaf part whose content is body text: a text type that is not an attachment (a file name alone does not make
/// it one, as in mailparser).
fn is_body_text(part: &MessagePart<'_>, mime: &str) -> bool {
    TEXT_TYPES.contains(&mime) && is_inline(part)
}

/// An embedded message (message/rfc822) is read as part of the mail only when it is marked inline and its content
/// is not transfer-encoded, as mailparser (mailsplit) does and gmail_body.rs fetches it.
fn is_embedded_message(part: &MessagePart<'_>) -> bool {
    part.content_disposition()
        .is_some_and(|d| d.ctype().eq_ignore_ascii_case("inline"))
        && part.encoding == Encoding::None
}

/// The decoded content of a leaf part as text (a delivery status is not a text/* part for mail-parser).
fn part_text(part: &MessagePart<'_>) -> Option<String> {
    match &part.body {
        PartType::Text(t) | PartType::Html(t) => Some(t.to_string()),
        PartType::Binary(b) | PartType::InlineBinary(b) => {
            Some(String::from_utf8_lossy(b).into_owned())
        }
        PartType::Message(_) | PartType::Multipart(_) => None,
    }
}

/// Which kinds of body text the message has, also in its inline embedded messages (mailparser's `hasText` and
/// `hasHtml`): an HTML part outside a multipart/alternative is added to the text only when there is a text part,
/// and the header lines of an embedded message go into the text, or into the HTML, only when there is such a part.
#[derive(Clone, Copy, Default)]
struct Kinds {
    text: bool,
    html: bool,
}

fn kinds(mail: &Mail<'_>, id: u32, k: &mut Kinds) {
    let Some(part) = mail.part(id) else {
        return;
    };
    match &part.body {
        PartType::Multipart(children) => children.iter().for_each(|&c| kinds(mail, c, k)),
        PartType::Message(inner) => {
            if is_embedded_message(part) {
                kinds(inner, 0, k);
            }
        }
        _ => {
            let mime = mime_type(part);
            if is_body_text(part, &mime) {
                if mime == "text/html" {
                    k.html = true;
                } else {
                    k.text = true;
                }
            }
        }
    }
}

/// The text of an RFC 822 message as mailparser assembles it (`getTextContent`), piece by piece, and its HTML
/// parts for a mail whose text turns out empty.
#[derive(Default)]
struct BodyText {
    kinds: Kinds,
    pieces: Vec<String>,
    html_parts: Vec<String>,
    /// A text/plain or delivery status piece has text.
    plain: bool,
    /// A converted HTML piece has text.
    html: bool,
}

impl BodyText {
    fn of(mail: &Mail<'_>) -> BodyText {
        let mut b = BodyText::default();
        kinds(mail, 0, &mut b.kinds);
        b.walk(mail, 0, false);
        b
    }

    fn walk(&mut self, mail: &Mail<'_>, id: u32, alternative: bool) {
        let Some(part) = mail.part(id) else {
            return;
        };
        match &part.body {
            PartType::Multipart(children) => {
                let alternative = alternative || mime_type(part) == "multipart/alternative";
                for &c in children {
                    self.walk(mail, c, alternative);
                }
            }
            PartType::Message(inner) => {
                if is_embedded_message(part) {
                    let lines = embedded_header(inner);
                    if self.kinds.html {
                        let rows: String = lines
                            .iter()
                            .map(|l| format!("<div>{}</div>", escape_html(l)))
                            .collect();
                        self.html_parts.push(rows);
                    }
                    if self.kinds.text {
                        self.pieces.push(format!("\n{}\n", lines.join("\n")));
                    }
                    self.walk(inner, 0, alternative);
                }
            }
            _ => {
                let mime = mime_type(part);
                if !is_body_text(part, &mime) {
                    return;
                }
                let Some(text) = part_text(part) else {
                    return;
                };
                if mime == "text/html" {
                    // An HTML twin of a text part stays out of the text; without any text part the HTML is
                    // converted as a whole (see parse_rfc822)
                    if !alternative && self.kinds.text {
                        let t = html_to_text(&text);
                        self.html |= !js::trim(&t).is_empty();
                        self.pieces.push(t);
                    }
                    self.html_parts.push(text);
                    return;
                }
                let text = if mime == "text/plain" {
                    flowed_text(part, text)
                } else {
                    text
                };
                self.plain |= !js::trim(&text).is_empty();
                self.pieces.push(text);
            }
        }
    }
}

/// `<`, `>`, `&` and `"` as entities, for text put into HTML.
fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The header lines mailparser puts in front of an inline embedded message: From, Subject, Date (in UTC, as
/// JavaScript's `toUTCString`), To, Cc and Bcc, those that are there.
fn embedded_header(m: &Mail<'_>) -> Vec<String> {
    fn addresses(a: &Address<'_>) -> String {
        let one = |x: &mail_parser::Addr<'_>| {
            let name = x.name().filter(|n| !n.is_empty());
            let quoted =
                name.map(|n| format!("\"{}\"", n.replace('\\', "\\\\").replace('"', "\\\"")));
            match (quoted, x.address().filter(|a| !a.is_empty())) {
                (Some(n), Some(a)) => format!("{n} <{a}>"),
                (Some(n), None) => n,
                (None, Some(a)) => a.to_string(),
                (None, None) => String::new(),
            }
        };
        match a {
            Address::List(list) => list.iter().map(one).collect::<Vec<_>>().join(", "),
            Address::Group(groups) => groups
                .iter()
                .map(|g| {
                    let members = g.addresses.iter().map(one).collect::<Vec<_>>().join(", ");
                    match g.name.as_deref().filter(|n| !n.is_empty()) {
                        Some(n) => format!("\"{n}\": {members};"),
                        None => members,
                    }
                })
                .collect::<Vec<_>>()
                .join(", "),
        }
    }
    let mut lines = Vec::new();
    if let Some(a) = m.from() {
        lines.push(format!("From: {}", addresses(a)));
    }
    if let Some(s) = m.subject().filter(|s| !s.is_empty()) {
        lines.push(format!("Subject: {s}"));
    }
    if let Some(d) = m.date().filter(|d| d.is_valid()) {
        lines.push(format!("Date: {}", utc_string(d.to_timestamp())));
    }
    for (key, a) in [("To", m.to()), ("Cc", m.cc()), ("Bcc", m.bcc())] {
        if let Some(a) = a {
            lines.push(format!("{key}: {}", addresses(a)));
        }
    }
    lines
}

/// Epoch seconds as JavaScript's `Date.prototype.toUTCString` writes them ("Thu, 03 Dec 2026 10:00:00 GMT").
fn utc_string(secs: i64) -> String {
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // civil_from_days (H. Hinnant), the inverse of days_from_civil below
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{}, {d:02} {} {y:04} {:02}:{:02}:{:02} GMT",
        DAYS[(days + 4).rem_euclid(7) as usize],
        MONTHS[(m - 1) as usize],
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// A text/plain part with `format=flowed` is decoded as RFC 3676 says (as mailparser does); other text is kept.
fn flowed_text(part: &MessagePart<'_>, text: String) -> String {
    let Some(ct) = part.content_type() else {
        return text;
    };
    let is = |name: &str, value: &str| {
        ct.attribute(name)
            .is_some_and(|v| v.trim().eq_ignore_ascii_case(value))
    };
    if is("format", "flowed") {
        decode_flowed(&text, is("delsp", "yes"))
    } else {
        text
    }
}

/// RFC 3676 format=flowed (port of libmime's `decodeFlowed`): a line ending in a space continues on the next line
/// of the same quote depth (with `del_sp`, that space goes), the space-stuffing at the start of a line goes, and
/// the signature separator "-- " is never joined. Lines end in "\n" afterwards.
pub fn decode_flowed(input: &str, del_sp: bool) -> String {
    let mut result: Vec<String> = Vec::new();
    // The current paragraph, its quote depth and the original quote prefix ("> ", ">>" ...)
    let mut para = String::new();
    let mut depth = 0;
    let mut prefix = String::new();
    for (i, line) in input.split('\n').enumerate() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let line_depth = line.bytes().take_while(|&b| b == b'>').count();
        // The one space after the quote marker is space-stuffing
        let prefix_len = if line_depth > 0 && line.as_bytes().get(line_depth) == Some(&b' ') {
            line_depth + 1
        } else {
            line_depth
        };
        let content = &line[prefix_len..];
        let soft = line_depth == depth && para.ends_with(' ') && para != "-- ";
        if soft {
            if del_sp {
                para.pop();
                para.push_str(content);
            } else if line_depth > 0 {
                para.push_str(content);
            } else {
                // Without delsp the text is wrapped after spaces only, so a leading space is stuffing
                para.push_str(content.strip_prefix(' ').unwrap_or(content));
            }
        } else {
            if i > 0 {
                result.push(format!("{prefix}{para}"));
            }
            para.clear();
            para.push_str(content);
            depth = line_depth;
            prefix = line[..prefix_len].to_string();
        }
    }
    if !para.is_empty() || !prefix.is_empty() {
        result.push(format!("{prefix}{para}"));
    }
    // The space-stuffing of the first line of each paragraph (RFC 3676 section 4.4)
    result
        .iter()
        .map(|l| l.strip_prefix(' ').unwrap_or(l))
        .collect::<Vec<_>>()
        .join("\n")
}

/// A raw RFC 822 message (as IMAP delivers it) as a [`Message`]. The body text parts are the text (see the
/// module docs); only when they are empty the HTML parts are converted. `internal_date` is the server's arrival time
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

    let body = BodyText::of(&mail);
    let text = body.pieces.join("\n");
    // HTML converted next to text parts that are all empty: the text came from HTML all the same
    let mut text_from_html = body.html && !body.plain;
    msg.text = unify_line_breaks(
        if js::trim(&text).is_empty() && !body.html_parts.is_empty() {
            text_from_html = true;
            html_to_text(&body.html_parts.join("\n"))
        } else {
            text
        },
    );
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

    fn rfc822_text(raw: &[u8]) -> String {
        from_rfc822(raw, Source::Gmail, "x", None, false, T0).text
    }

    /// Shift_JIS needs mail-parser's encoding_rs tables (the `full-encoding` feature, on in the companion).
    #[cfg(feature = "full-encoding")]
    #[test]
    fn rfc822_multi_byte_charsets_are_decoded() {
        let mut raw =
            b"From: a@b.de\r\nContent-Type: text/plain; charset=Shift_JIS\r\n\r\n".to_vec();
        raw.extend_from_slice(&[
            0x83, 0x52, 0x81, 0x5b, 0x83, 0x68, 0x3a, 0x20, 0x33, 0x31, 0x34, 0x31, 0x35, 0x39,
        ]);
        assert_eq!(rfc822_text(&raw), "コード: 314159");
        let mut raw = b"From: a@b.de\r\nContent-Type: text/plain; charset=koi8-r\r\n\r\n".to_vec();
        raw.extend_from_slice(&[
            0xeb, 0xcf, 0xc4, 0x3a, 0x20, 0x32, 0x37, 0x31, 0x38, 0x32, 0x38,
        ]);
        assert_eq!(rfc822_text(&raw), "Код: 271828");
    }

    #[test]
    fn rfc822_inline_embedded_messages_are_read_attached_ones_not() {
        let raw = "From: me@example.com\r\nSubject: Fwd\r\nContent-Type: multipart/mixed; boundary=\"m\"\r\n\r\n\
--m\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nWeitergeleitet:\r\n\
--m\r\nContent-Type: message/rfc822\r\nContent-Disposition: inline\r\n\r\n\
From: =?UTF-8?Q?Shop_=C3=9Cbersicht?= <Shop@Example.org>\r\nTo: a@b.de, Bob <bob@b.de>\r\nSubject: Ihr Code\r\nDate: Thu, 03 Dec 2026 11:00:00 +0100\r\n\
Content-Type: multipart/alternative; boundary=\"i\"\r\n\r\n\
--i\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nCode 445566\r\n\
--i\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Code <b>999000</b></p>\r\n--i--\r\n\
--m\r\nContent-Type: message/rfc822\r\nContent-Disposition: attachment; filename=\"old.eml\"\r\n\r\n\
From: Hidden <hidden@example.org>\r\nSubject: Hidden\r\n\r\nHidden 999999\r\n--m--\r\n";
        let p = parse_rfc822(raw.as_bytes(), Source::Gmail, "x", None, false, T0);
        assert_eq!(
            p.message.text,
            "Weitergeleitet:\n\nFrom: \"Shop Übersicht\" <Shop@Example.org>\nSubject: Ihr Code\n\
Date: Thu, 03 Dec 2026 10:00:00 GMT\nTo: a@b.de, \"Bob\" <bob@b.de>\n\nCode 445566"
        );
        assert!(!p.text_from_html);
        // The outer message keeps its own sender and subject
        assert_eq!(
            (p.message.from.as_str(), p.message.subject.as_str()),
            ("me@example.com", "Fwd")
        );
        // Without a disposition (or transfer-encoded) an embedded message is an attachment, as in mailparser
        let plain = raw.replacen("Content-Disposition: inline\r\n", "", 1);
        assert_eq!(rfc822_text(plain.as_bytes()), "Weitergeleitet:");
        let encoded = raw.replacen(
            "Content-Disposition: inline\r\n",
            "Content-Disposition: inline\r\nContent-Transfer-Encoding: base64\r\n",
            1,
        );
        assert!(!rfc822_text(encoded.as_bytes()).contains("445566"));
    }

    #[test]
    fn rfc822_html_only_forward_has_its_header_lines_in_the_html() {
        // Without any text part mailparser puts the header lines into the HTML (a table), which is converted
        let raw = "From: me@example.com\r\nContent-Type: multipart/mixed; boundary=\"m\"\r\n\r\n\
--m\r\nContent-Type: message/rfc822\r\nContent-Disposition: inline\r\n\r\n\
From: shop@example.org\r\nSubject: Ihr <Code>\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Code <b>445566</b></p>\r\n--m--\r\n";
        let p = parse_rfc822(raw.as_bytes(), Source::Gmail, "x", None, false, T0);
        assert!(p.text_from_html);
        assert_eq!(
            p.message.text,
            "From: shop@example.org\nSubject: Ihr <Code>\nCode 445566"
        );
    }

    #[test]
    fn decode_flowed_follows_rfc_3676() {
        // delsp=yes: the space before a soft line break goes
        assert_eq!(
            decode_flowed(
                "Dein Code ist  \r\n908172. Er gilt 10 Min \r\nuten.\r\n",
                true
            ),
            "Dein Code ist 908172. Er gilt 10 Minuten."
        );
        // Without delsp the space stays; a line without a trailing space ends the paragraph
        assert_eq!(
            decode_flowed("Your code \r\nis 482913.\r\nThanks", false),
            "Your code is 482913.\nThanks"
        );
        // Space-stuffing goes, on the first line of a paragraph and on a continuation
        assert_eq!(decode_flowed(" From here \r\n  on", false), "From here  on");
        // Quotes join only at the same depth, without the continuation's marker
        assert_eq!(
            decode_flowed("> Code \r\n> 482913\r\n>> older \r\n> new", false),
            "> Code 482913\n>> older \n> new"
        );
        // The signature separator is never joined
        assert_eq!(decode_flowed("Text\r\n-- \r\nSig", false), "Text\n-- \nSig");
        assert_eq!(decode_flowed("", false), "");
    }

    #[test]
    fn rfc822_format_flowed_text_is_unwrapped() {
        let raw = "From: a@b.de\r\nContent-Type: text/plain; charset=utf-8; format=Flowed; DelSp=Yes\r\n\r\n\
Dein Code f\u{fc}r die Anmeldung ist  \r\n908172. Er gilt 10 Min \r\nuten.\r\n";
        assert_eq!(
            rfc822_text(raw.as_bytes()),
            "Dein Code für die Anmeldung ist 908172. Er gilt 10 Minuten."
        );
        // Not flowed: the lines stay as they are
        let fixed = raw.replace("; format=Flowed; DelSp=Yes", "");
        assert_eq!(
            rfc822_text(fixed.as_bytes()),
            "Dein Code für die Anmeldung ist  \n908172. Er gilt 10 Min \nuten.\n"
        );
    }

    #[test]
    fn rfc822_inline_html_next_to_a_text_part_is_added() {
        let mixed = "From: a@b.de\r\nContent-Type: multipart/mixed; boundary=\"m\"\r\n\r\n\
--m\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nCode: 604311\r\n\
--m\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Disposition: attachment; filename=\"log.txt\"\r\n\r\nOrder 99887766\r\n\
--m\r\nContent-Type: text/plain; charset=utf-8; name=\"named.txt\"\r\n\r\nKundennummer 55443322\r\n\
--m\r\nContent-Type: text/html; charset=utf-8\r\nContent-Disposition: inline\r\n\r\n<p>Footer 2026</p>\r\n--m--\r\n";
        let p = parse_rfc822(mixed.as_bytes(), Source::Gmail, "x", None, false, T0);
        assert_eq!(
            p.message.text,
            "Code: 604311\nKundennummer 55443322\nFooter 2026"
        );
        assert!(!p.text_from_html);
        // Inside a multipart/alternative the HTML is the twin of the text and stays out
        let alt = mixed.replacen("multipart/mixed", "multipart/alternative", 1);
        assert_eq!(
            rfc822_text(alt.as_bytes()),
            "Code: 604311\nKundennummer 55443322"
        );
        // HTML parts of a mail without any text part are converted all together, as before
        let html_only = "From: a@b.de\r\nContent-Type: multipart/mixed; boundary=\"m\"\r\n\r\n\
--m\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Code 1</p>\r\n\
--m\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>482913</p>\r\n--m--\r\n";
        let p = parse_rfc822(html_only.as_bytes(), Source::Gmail, "x", None, false, T0);
        assert!(p.text_from_html);
        assert_eq!(p.message.text, "Code 1\n482913");
        // An empty text part next to the HTML: the text comes from the HTML
        let empty = mixed
            .replacen("Code: 604311", "", 1)
            .replacen("Kundennummer 55443322", " ", 1);
        let p = parse_rfc822(empty.as_bytes(), Source::Gmail, "x", None, false, T0);
        assert!(p.text_from_html);
        assert!(p.message.text.contains("Footer 2026"));
    }

    #[test]
    fn rfc822_delivery_status_is_text() {
        let raw = "From: mailer-daemon@example.com\r\nContent-Type: multipart/report; report-type=delivery-status; boundary=\"r\"\r\n\r\n\
--r\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nDelivery failed.\r\n\
--r\r\nContent-Type: message/delivery-status\r\n\r\nReporting-MTA: dns; mx.example.com\r\nStatus: 5.1.1\r\n--r--\r\n";
        assert_eq!(
            rfc822_text(raw.as_bytes()),
            "Delivery failed.\nReporting-MTA: dns; mx.example.com\nStatus: 5.1.1"
        );
    }

    #[test]
    fn utc_string_like_javascript() {
        assert_eq!(utc_string(0), "Thu, 01 Jan 1970 00:00:00 GMT");
        assert_eq!(utc_string(1_796_378_400), "Fri, 04 Dec 2026 10:00:00 GMT");
        assert_eq!(utc_string(951_782_400), "Tue, 29 Feb 2000 00:00:00 GMT");
        assert_eq!(utc_string(-1), "Wed, 31 Dec 1969 23:59:59 GMT");
    }
}
