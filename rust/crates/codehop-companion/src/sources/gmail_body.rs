//! Reads only what the code search needs from a Gmail message instead of the whole message with its attachments
//! (port of companion/src/sources/gmail-body.js).
//!
//! The first FETCH ([`META_ITEMS`]) asks for UID, labels, INTERNALDATE, BODYSTRUCTURE and the first [`WHOLE_BELOW`]
//! bytes of the message. A message shorter than that (most code mails) has then arrived whole and is read as it is.
//! For a longer one, [`plan_body`] picks from the BODYSTRUCTURE the parts that end up as the mail's text (inline
//! text/plain, text/html and message/delivery-status parts, inline embedded messages), and a second FETCH loads a
//! few header fields and only those parts, each capped at [`PART_CAP`] bytes (text/html at [`HTML_PART_CAP`]).
//! [`build_source`] puts them back together into a small RFC 822 message with the same MIME tree minus the
//! attachments, which parses to the same from, subject, Authentication-Results and text as the whole message.
//! HTML alternatives of a text/plain part are loaded only if the text turns out empty (see [`read_mail`]).

use std::collections::HashMap;

use tokio::io::{AsyncRead, AsyncWrite};

use crate::imap::bodystructure::BodyNode;
use crate::imap::client::{Client, FetchRow, Result};
use crate::imap::proto::Value;

/// Messages shorter than this come whole with the first FETCH (a second round trip would cost more than the bytes).
pub const WHOLE_BELOW: usize = 64 * 1024;
/// Per text part. A code is near the top of a mail; a huge part must not stall the loop or fill the memory.
pub const PART_CAP: usize = 256 * 1024;
/// Per text/html part, lower: HTML is read only when there is no plain text, and converting it needs many times
/// its size in memory. 128 KB still reaches a code placed after a large style block in the head of an HTML mail.
pub const HTML_PART_CAP: usize = 128 * 1024;
/// When the server sends no usable BODYSTRUCTURE, the start of the raw message is read instead (bounded as well).
pub const SOURCE_CAP: usize = 1024 * 1024;
/// More text parts than this in one mail is not a real mail; the rest are left out.
pub const MAX_TEXT_PARTS: usize = 32;

/// Header fields of the message itself: what the source reads (From, Subject, Date, Authentication-Results; the
/// server returns them in message order, so the topmost Authentication-Results stays first) and the content
/// fields needed when the message is a single part.
pub const ROOT_HEADERS: [&str; 8] = [
    "FROM",
    "SUBJECT",
    "DATE",
    "AUTHENTICATION-RESULTS",
    "MIME-VERSION",
    "CONTENT-TYPE",
    "CONTENT-TRANSFER-ENCODING",
    "CONTENT-DISPOSITION",
];

/// The items of the first FETCH.
pub fn meta_items(with_source: bool) -> String {
    let mut s = String::from("UID X-GM-LABELS INTERNALDATE BODYSTRUCTURE");
    if with_source {
        s.push_str(&format!(" BODY.PEEK[]<0.{WHOLE_BELOW}>"));
    }
    s
}

/// One row of the first FETCH.
#[derive(Clone, Debug, Default)]
pub struct MetaRow {
    pub uid: u32,
    pub labels: Vec<String>,
    /// INTERNALDATE in epoch milliseconds
    pub internal_date: Option<i64>,
    pub body_structure: Option<BodyNode>,
    /// The first bytes of the message (whole if shorter than asked for); None when not requested.
    pub source: Option<Vec<u8>>,
}

impl MetaRow {
    pub fn from_fetch(row: &FetchRow) -> Option<MetaRow> {
        let uid = row.uid()?;
        let labels = row
            .get("X-GM-LABELS")
            .and_then(Value::as_list)
            .map(|l| l.iter().filter_map(Value::text).collect())
            .unwrap_or_default();
        let internal_date = row
            .get("INTERNALDATE")
            .and_then(Value::text)
            .and_then(|d| parse_internal_date(&d));
        let body_structure = row
            .get("BODYSTRUCTURE")
            .and_then(crate::imap::bodystructure::parse);
        let source = row.get("BODY[]").map(|v| match v {
            Value::Str(b) => b.clone(),
            _ => Vec::new(),
        });
        Some(MetaRow {
            uid,
            labels,
            internal_date,
            body_structure,
            source,
        })
    }

    /// Sent mails and drafts are in "All Mail" too: they hold no codes for us.
    pub fn is_own(&self) -> bool {
        self.labels
            .iter()
            .any(|l| l.eq_ignore_ascii_case("\\Sent") || l.eq_ignore_ascii_case("\\Draft"))
    }
}

/// `04-Dec-2026 15:59:58 +0000` (the day may be space-padded)
pub fn parse_internal_date(s: &str) -> Option<i64> {
    let t = s.trim();
    chrono::DateTime::parse_from_str(t, "%d-%b-%Y %H:%M:%S %z")
        .or_else(|_| chrono::DateTime::parse_from_str(&format!("0{t}"), "%d-%b-%Y %H:%M:%S %z"))
        .ok()
        .map(|d| d.timestamp_millis())
}

/// An item of the second FETCH: a whole section (`1.MIME`) or the start of one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Section(String),
    Partial { key: String, max: usize },
}

impl Item {
    pub fn key(&self) -> &str {
        match self {
            Item::Section(k) | Item::Partial { key: k, .. } => k,
        }
    }

    fn fetch_spec(&self) -> String {
        match self {
            Item::Section(k) => format!("BODY.PEEK[{k}]"),
            Item::Partial { key, max } => format!("BODY.PEEK[{key}]<0.{max}>"),
        }
    }
}

#[derive(Clone, Debug)]
pub enum PlanNode {
    Multipart {
        type_: String,
        children: Vec<PlanNode>,
    },
    Message {
        node: BodyNode,
        mime_key: String,
        header_key: String,
        body: Box<PlanNode>,
    },
    Leaf {
        node: BodyNode,
        mime_key: Option<String>,
        body_key: Option<String>,
    },
}

/// The sections to fetch and the tree [`build_source`] writes.
#[derive(Clone, Debug)]
pub struct Plan {
    pub items: Vec<Item>,
    pub root: PlanNode,
    /// HTML alternatives left out because the mail has a non-empty text/plain part.
    pub skipped: usize,
}

const TEXT_TYPES: [&str; 3] = ["text/plain", "text/html", "message/delivery-status"];

/// A part without disposition or with "inline" counts as body text; anything else is an attachment.
fn is_inline_text(n: &BodyNode) -> bool {
    TEXT_TYPES.contains(&n.type_.as_str()) && n.disposition.as_deref().is_none_or(|d| d == "inline")
}

/// An attached message is read as part of the mail only when it is marked inline and not encoded.
fn is_embedded_message(n: &BodyNode) -> bool {
    n.type_ == "message/rfc822"
        && n.disposition.as_deref() == Some("inline")
        && n.encoding
            .as_deref()
            .is_none_or(|e| ["7bit", "8bit", "binary"].contains(&e))
        && !n.child_nodes.is_empty()
}

struct Planner {
    items: Vec<Item>,
    texts: usize,
    skipped: usize,
    plain: bool,
    plain_first: bool,
}

/// Where a node sits: `None` = a part inside a multipart, `Some("")` = the message itself, `Some("n")` = the
/// message embedded in part n.
type MessageRoot<'a> = Option<&'a str>;

impl Planner {
    fn visit(
        &mut self,
        node: &BodyNode,
        message_root: MessageRoot<'_>,
        alternative: bool,
    ) -> Option<PlanNode> {
        let part = node.part.clone().unwrap_or_default();
        if node.is_multipart() {
            let below = alternative || node.type_ == "multipart/alternative";
            let children: Vec<PlanNode> = node
                .child_nodes
                .iter()
                .filter_map(|c| self.visit(c, None, below))
                .collect();
            if children.is_empty() && message_root.is_none() {
                return None;
            }
            return Some(PlanNode::Multipart {
                type_: node.type_.clone(),
                children,
            });
        }
        if message_root.is_none() && is_embedded_message(node) {
            // Kept even without text: the embedded From/Subject/Date lines are part of the text
            let body = self.visit(&node.child_nodes[0], Some(&part), alternative)?;
            self.items.push(Item::Section(format!("{part}.MIME")));
            self.items.push(Item::Section(format!("{part}.HEADER")));
            return Some(PlanNode::Message {
                node: node.clone(),
                mime_key: format!("{part}.MIME"),
                header_key: format!("{part}.HEADER"),
                body: Box::new(body),
            });
        }
        let mut text = is_inline_text(node) && self.texts < MAX_TEXT_PARTS;
        if text && self.plain_first && alternative && node.type_ == "text/html" {
            text = false;
            self.skipped += 1;
        }
        if !text && message_root.is_none() {
            return None; // attachment: left out
        }
        let mut body_key = None;
        if text {
            self.texts += 1;
            if node.type_ == "text/plain" && node.size.unwrap_or(0) > 0 {
                self.plain = true;
            }
            let key = match message_root {
                None => part.clone(),
                Some("") => "TEXT".to_string(),
                Some(root) => format!("{root}.TEXT"),
            };
            let max = if node.type_ == "text/html" {
                HTML_PART_CAP
            } else {
                PART_CAP
            };
            self.items.push(Item::Partial {
                key: key.clone(),
                max,
            });
            body_key = Some(key);
        }
        // The content header of a message root is part of the message header; any other part has its own
        let mut mime_key = None;
        if message_root.is_none() {
            let k = format!("{part}.MIME");
            self.items.push(Item::Section(k.clone()));
            mime_key = Some(k);
        }
        Some(PlanNode::Leaf {
            node: node.clone(),
            mime_key,
            body_key,
        })
    }
}

/// `plain_first`: leave out text/html parts inside a multipart/alternative when the mail has a non-empty
/// text/plain part; [`read_mail`] loads the mail again with them if the text turns out empty (`skipped > 0`).
/// None for a structure this does not handle (read the raw message then).
pub fn plan_body(bs: Option<&BodyNode>, plain_first: bool) -> Option<Plan> {
    let bs = bs?;
    if bs.type_.is_empty() || bs.type_ == "message/rfc822" {
        return None;
    }
    let mut p = Planner {
        items: Vec::new(),
        texts: 0,
        skipped: 0,
        plain: false,
        plain_first,
    };
    let root = p.visit(bs, Some(""), false)?;
    // Without a text/plain part the HTML would be needed anyway: no point in a second round trip
    if p.skipped > 0 && !p.plain {
        return plan_body(Some(bs), false);
    }
    Some(Plan {
        items: p.items,
        root,
        skipped: p.skipped,
    })
}

/// A header block without its blank line, ending in one CRLF (or empty). Bytes are kept as they are.
fn header_block(buf: &[u8]) -> Vec<u8> {
    let mut end = buf.len();
    while end > 0 && matches!(buf[end - 1], b'\r' | b'\n') {
        end -= 1;
    }
    let mut out = buf[..end].to_vec();
    if !out.is_empty() {
        out.extend_from_slice(b"\r\n");
    }
    out
}

/// Replaces every Content-Type field (with its folded lines) of a header block by one with the given value.
fn with_content_type(block: &[u8], value: &str) -> Vec<u8> {
    let mut fields: Vec<Vec<u8>> = Vec::new();
    let mut cur: Vec<u8> = Vec::new();
    let mut i = 0;
    while i < block.len() {
        // a line break not followed by space or tab ends a field
        let (is_break, len) = if block[i..].starts_with(b"\r\n") {
            (true, 2)
        } else if block[i] == b'\n' {
            (true, 1)
        } else {
            (false, 1)
        };
        if is_break && !matches!(block.get(i + len), Some(b' ' | b'\t')) {
            fields.push(std::mem::take(&mut cur));
            i += len;
            continue;
        }
        cur.extend_from_slice(&block[i..i + len]);
        i += len;
    }
    fields.push(cur);
    let mut kept: Vec<Vec<u8>> = fields
        .into_iter()
        .filter(|f| {
            if f.is_empty() {
                return false;
            }
            let name_end = f.iter().position(|&b| b == b':').unwrap_or(f.len());
            !String::from_utf8_lossy(&f[..name_end])
                .trim_end()
                .eq_ignore_ascii_case("content-type")
        })
        .collect();
    kept.push(format!("Content-Type: {value}").into_bytes());
    let mut out = kept.join(&b"\r\n"[..]);
    out.extend_from_slice(b"\r\n");
    out
}

fn quote(v: &str) -> String {
    let mut s = String::from("\"");
    for c in v.chars() {
        if c == '"' || c == '\\' {
            s.push('\\');
        }
        s.push(c);
    }
    s.push('"');
    s
}

fn params(p: &[(String, String)]) -> String {
    p.iter()
        .map(|(k, v)| format!("; {k}={}", quote(v)))
        .collect()
}

/// Content header written from the BODYSTRUCTURE, for a server that answers a .MIME section with nothing.
fn synthesize_header(n: &BodyNode) -> Vec<u8> {
    let mut h = format!("Content-Type: {}{}\r\n", n.type_, params(&n.parameters));
    if let Some(e) = &n.encoding {
        h.push_str(&format!("Content-Transfer-Encoding: {e}\r\n"));
    }
    if let Some(d) = &n.disposition {
        h.push_str(&format!(
            "Content-Disposition: {d}{}\r\n",
            params(&n.disposition_parameters)
        ));
    }
    h.into_bytes()
}

/// Puts the fetched header fields and parts back together into one RFC 822 message.
/// `parts`: the sections of the second FETCH by upper-case key (`1.1`, `1.1.MIME`, `TEXT`).
pub fn build_source(root_header: &[u8], plan: &Plan, parts: &HashMap<String, Vec<u8>>) -> Vec<u8> {
    let mut out = Vec::new();
    fn entity(
        out: &mut Vec<u8>,
        block: Vec<u8>,
        node: &PlanNode,
        parts: &HashMap<String, Vec<u8>>,
    ) {
        let part = |key: &Option<String>| key.as_ref().and_then(|k| parts.get(k));
        match node {
            PlanNode::Multipart { type_, children } => {
                let boundary = format!(
                    "----=_codehop_{}",
                    crate::util::hex(&crate::util::random_bytes(12))
                );
                out.extend_from_slice(&with_content_type(
                    &block,
                    &format!("{type_}; boundary=\"{boundary}\""),
                ));
                out.extend_from_slice(b"\r\n");
                for child in children {
                    out.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
                    let child_block = match child {
                        PlanNode::Multipart { .. } => Vec::new(),
                        PlanNode::Message { node, mime_key, .. }
                        | PlanNode::Leaf {
                            node,
                            mime_key: Some(mime_key),
                            ..
                        } => match part(&Some(mime_key.clone())) {
                            Some(m) if !m.is_empty() => header_block(m),
                            _ => synthesize_header(node),
                        },
                        PlanNode::Leaf {
                            node,
                            mime_key: None,
                            ..
                        } => synthesize_header(node),
                    };
                    entity(out, child_block, child, parts);
                    out.extend_from_slice(b"\r\n");
                }
                out.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
            }
            PlanNode::Message {
                header_key, body, ..
            } => {
                out.extend_from_slice(&block);
                out.extend_from_slice(b"\r\n");
                let header = part(&Some(header_key.clone()))
                    .map(|h| header_block(h))
                    .unwrap_or_default();
                entity(out, header, body, parts);
            }
            PlanNode::Leaf { body_key, .. } => {
                out.extend_from_slice(&block);
                out.extend_from_slice(b"\r\n");
                if let Some(b) = part(body_key) {
                    out.extend_from_slice(b);
                }
            }
        }
    }
    entity(&mut out, header_block(root_header), &plan.root, parts);
    out
}

/// The FETCH items for the header fields and the planned parts.
pub fn plan_fetch_items(plan: &Plan) -> String {
    let mut s = format!("UID BODY.PEEK[HEADER.FIELDS ({})]", ROOT_HEADERS.join(" "));
    for item in &plan.items {
        s.push(' ');
        s.push_str(&item.fetch_spec());
    }
    s
}

fn bytes_of(v: &Value) -> Vec<u8> {
    match v {
        Value::Str(b) => b.clone(),
        _ => Vec::new(),
    }
}

/// Loads what is needed of message `uid` and returns it as one RFC 822 message. `plan` None: the start of the
/// raw message.
pub async fn fetch_source<S: AsyncRead + AsyncWrite + Unpin>(
    client: &mut Client<S>,
    uid: u32,
    plan: Option<&Plan>,
) -> Result<Vec<u8>> {
    let timeout = std::time::Duration::from_secs(120);
    let Some(plan) = plan else {
        let rows = client
            .uid_fetch(
                &uid.to_string(),
                &format!("UID BODY.PEEK[]<0.{SOURCE_CAP}>"),
                timeout,
            )
            .await?;
        return Ok(rows
            .iter()
            .find(|r| r.uid() == Some(uid))
            .and_then(|r| r.get("BODY[]"))
            .map(bytes_of)
            .unwrap_or_default());
    };
    let rows = client
        .uid_fetch(&uid.to_string(), &plan_fetch_items(plan), timeout)
        .await?;
    let Some(row) = rows.iter().find(|r| r.uid() == Some(uid)) else {
        return Ok(build_source(&[], plan, &HashMap::new()));
    };
    let header = row
        .get_prefix("BODY[HEADER.FIELDS")
        .map(bytes_of)
        .unwrap_or_default();
    let mut parts = HashMap::new();
    for item in &plan.items {
        if let Some(v) = row.get(&format!("BODY[{}]", item.key().to_ascii_uppercase())) {
            if !matches!(v, Value::Nil) {
                parts.insert(item.key().to_ascii_uppercase(), bytes_of(v));
            }
        }
    }
    Ok(build_source(&header, plan, &parts))
}

/// A mail as the source hands it on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReadMail {
    pub from: String,
    pub from_name: String,
    pub subject: String,
    /// The plain text, or the HTML converted to text when there is no plain text.
    pub text: String,
    pub auth_results: Vec<String>,
    pub date: Option<i64>,
    /// The plain text parts were empty (the text, if any, came from HTML).
    pub plain_empty: bool,
}

/// Parses an RFC 822 message.
pub fn parse_mail(raw: &[u8]) -> ReadMail {
    mail_bridge::parse(raw)
}

/// Reads message `m` (a row of the first FETCH). `whole_below`: for tests, 0 takes the part-by-part path for
/// every message.
pub async fn read_mail<S: AsyncRead + AsyncWrite + Unpin>(
    client: &mut Client<S>,
    m: &MetaRow,
    whole_below: usize,
) -> Result<ReadMail> {
    // Fewer bytes than asked for: the first FETCH brought the whole message
    if let Some(src) = &m.source {
        if src.len() < whole_below.min(WHOLE_BELOW) {
            return Ok(parse_mail(src));
        }
    }
    let plan = plan_body(m.body_structure.as_ref(), true);
    let mail = parse_mail(&fetch_source(client, m.uid, plan.as_ref()).await?);
    match &plan {
        Some(p) if mail.plain_empty && p.skipped > 0 => {
            // The text/plain parts were empty after all: load the HTML alternatives too
            let full = plan_body(m.body_structure.as_ref(), false);
            Ok(parse_mail(
                &fetch_source(client, m.uid, full.as_ref()).await?,
            ))
        }
        _ => Ok(mail),
    }
}

// TODO(core): replace with codehop_core::mail RFC 822 parsing once it is settled (core-requests.md, item 5).
mod mail_bridge {
    use super::ReadMail;

    pub fn parse(raw: &[u8]) -> ReadMail {
        let text = String::from_utf8_lossy(raw).replace("\r\n", "\n");
        let (head, body) = text.split_once("\n\n").unwrap_or((&text, ""));
        let mut fields: Vec<(String, String)> = Vec::new();
        for line in head.lines() {
            if line.starts_with([' ', '\t']) {
                if let Some(last) = fields.last_mut() {
                    last.1.push(' ');
                    last.1.push_str(line.trim());
                }
            } else if let Some((k, v)) = line.split_once(':') {
                fields.push((k.trim().to_lowercase(), v.trim().to_string()));
            }
        }
        let get = |n: &str| fields.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone());
        let from_raw = get("from").unwrap_or_default();
        let (from_name, from) = match from_raw.rsplit_once('<') {
            Some((name, addr)) => (
                name.trim().trim_matches('"').to_string(),
                addr.trim_end_matches('>').to_string(),
            ),
            None => (String::new(), from_raw.clone()),
        };
        let text = body.trim_end_matches('\n').to_string();
        ReadMail {
            from,
            from_name,
            subject: get("subject").unwrap_or_default(),
            plain_empty: text.is_empty(),
            text,
            auth_results: fields
                .iter()
                .filter(|(k, _)| k == "authentication-results")
                .map(|(_, v)| v.clone())
                .collect(),
            date: get("date").and_then(|d| crate::util::parse_date_ms(&d)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaf(part: &str, t: &str, size: u64) -> BodyNode {
        BodyNode {
            part: Some(part.into()),
            type_: t.into(),
            size: Some(size),
            ..BodyNode::default()
        }
    }

    #[test]
    fn caps_per_type() {
        let mut html = leaf("2", "text/html", 10);
        html.disposition = Some("inline".into());
        let bs = BodyNode {
            type_: "multipart/mixed".into(),
            child_nodes: vec![leaf("1", "text/plain", 10), html],
            ..BodyNode::default()
        };
        let plan = plan_body(Some(&bs), false).unwrap();
        let partials: Vec<&Item> = plan
            .items
            .iter()
            .filter(|i| matches!(i, Item::Partial { .. }))
            .collect();
        assert_eq!(
            partials,
            [
                &Item::Partial {
                    key: "1".into(),
                    max: PART_CAP
                },
                &Item::Partial {
                    key: "2".into(),
                    max: HTML_PART_CAP
                }
            ]
        );
    }

    #[test]
    fn content_type_replaced_with_folded_lines() {
        let block =
            b"From: a\r\nContent-Type: multipart/mixed;\r\n boundary=\"x\"\r\nSubject: s\r\n";
        let out = with_content_type(block, "multipart/mixed; boundary=\"y\"");
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "From: a\r\nSubject: s\r\nContent-Type: multipart/mixed; boundary=\"y\"\r\n"
        );
        assert_eq!(header_block(b"A: b\r\n\r\n"), b"A: b\r\n");
        assert_eq!(header_block(b""), b"");
    }

    #[test]
    fn internal_dates() {
        assert_eq!(
            parse_internal_date("04-Dec-2026 15:59:58 +0000"),
            Some(1_796_399_998_000)
        );
        assert_eq!(
            parse_internal_date(" 4-Dec-2026 16:59:58 +0100"),
            Some(1_796_399_998_000)
        );
        assert_eq!(parse_internal_date("garbage"), None);
    }
}
