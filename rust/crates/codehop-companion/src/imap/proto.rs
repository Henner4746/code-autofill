//! IMAP response reading and parsing (RFC 3501), for the subset the Gmail source uses.

use std::io;

use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt};

/// Largest literal accepted in one response (a partial fetch is at most 1 MB; this leaves room).
pub const MAX_LITERAL: usize = 64 * 1024 * 1024;
/// Largest response line without literals.
const MAX_LINE: usize = 1024 * 1024;

/// Reads one complete response: a line, with every `{n}` literal and the line text after it. The final CRLF is
/// removed; literals stay inline as `{n}\r\n<n bytes>`.
pub async fn read_response<R: AsyncBufRead + Unpin>(r: &mut R) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let start = out.len();
        let n = r.read_until(b'\n', &mut out).await?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "connection closed by the server",
            ));
        }
        if out.len() - start > MAX_LINE {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "response line too long",
            ));
        }
        if !out.ends_with(b"\n") {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "connection closed by the server",
            ));
        }
        match literal_len(&out[start..]) {
            Some(len) => {
                if len > MAX_LITERAL {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "literal too large",
                    ));
                }
                let at = out.len();
                out.resize(at + len, 0);
                r.read_exact(&mut out[at..]).await?;
            }
            None => {
                out.pop();
                if out.ends_with(b"\r") {
                    out.pop();
                }
                return Ok(out);
            }
        }
    }
}

/// `{n}` or `{n+}` at the end of a line (before CRLF).
fn literal_len(line: &[u8]) -> Option<usize> {
    let mut l = line;
    while let Some((last, rest)) = l.split_last() {
        if *last == b'\n' || *last == b'\r' {
            l = rest;
        } else {
            break;
        }
    }
    let l = l.strip_suffix(b"}")?;
    let open = l.iter().rposition(|&b| b == b'{')?;
    let digits = &l[open + 1..];
    let digits = digits.strip_suffix(b"+").unwrap_or(digits);
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(digits).ok()?.parse().ok()
}

/// A parsed value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Nil,
    Num(u64),
    Atom(String),
    /// A quoted string or literal, as bytes.
    Str(Vec<u8>),
    List(Vec<Value>),
}

impl Value {
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Value::Str(b) => Some(b),
            Value::Atom(a) => Some(a.as_bytes()),
            _ => None,
        }
    }

    /// Text of a string, atom or number (latin1 for bytes that are not UTF-8).
    pub fn text(&self) -> Option<String> {
        match self {
            Value::Str(b) => Some(match std::str::from_utf8(b) {
                Ok(s) => s.to_string(),
                Err(_) => b.iter().map(|&c| c as char).collect(),
            }),
            Value::Atom(a) => Some(a.clone()),
            Value::Num(n) => Some(n.to_string()),
            _ => None,
        }
    }

    pub fn as_num(&self) -> Option<u64> {
        match self {
            Value::Num(n) => Some(*n),
            Value::Atom(_) | Value::Str(_) => self.text()?.parse().ok(),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&[Value]> {
        match self {
            Value::List(v) => Some(v),
            _ => None,
        }
    }
}

/// A cursor over one response.
pub struct Parser<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    pub fn new(b: &'a [u8]) -> Parser<'a> {
        Parser { b, pos: 0 }
    }

    pub fn rest(&self) -> &'a [u8] {
        &self.b[self.pos..]
    }

    pub fn at_end(&self) -> bool {
        self.pos >= self.b.len()
    }

    fn peek(&self) -> Option<u8> {
        self.b.get(self.pos).copied()
    }

    pub fn skip_spaces(&mut self) {
        while self.peek() == Some(b' ') {
            self.pos += 1;
        }
    }

    fn err(&self, what: &str) -> io::Error {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "cannot parse the IMAP response ({what} at byte {})",
                self.pos
            ),
        )
    }

    /// An atom: up to a space, a parenthesis or the end. Brackets are read with everything inside them (section
    /// specifiers like `BODY[HEADER.FIELDS (FROM)]`), and a partial `<n>` right after a bracket is kept.
    pub fn atom(&mut self) -> io::Result<String> {
        let start = self.pos;
        while let Some(c) = self.peek() {
            match c {
                b'[' => {
                    let close = self.b[self.pos..]
                        .iter()
                        .position(|&x| x == b']')
                        .ok_or_else(|| self.err("unclosed bracket"))?;
                    self.pos += close + 1;
                    if self.peek() == Some(b'<') {
                        let close = self.b[self.pos..]
                            .iter()
                            .position(|&x| x == b'>')
                            .ok_or_else(|| self.err("unclosed partial"))?;
                        self.pos += close + 1;
                    }
                }
                b' ' | b'(' | b')' | b'\r' | b'\n' => break,
                _ => self.pos += 1,
            }
        }
        if self.pos == start {
            return Err(self.err("expected an atom"));
        }
        Ok(String::from_utf8_lossy(&self.b[start..self.pos]).into_owned())
    }

    fn quoted(&mut self) -> io::Result<Vec<u8>> {
        self.pos += 1;
        let mut out = Vec::new();
        loop {
            match self.peek() {
                None => return Err(self.err("unclosed string")),
                Some(b'"') => {
                    self.pos += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    let c = *self
                        .b
                        .get(self.pos + 1)
                        .ok_or_else(|| self.err("bad escape"))?;
                    out.push(c);
                    self.pos += 2;
                }
                Some(c) => {
                    out.push(c);
                    self.pos += 1;
                }
            }
        }
    }

    fn literal(&mut self) -> io::Result<Vec<u8>> {
        let close = self.b[self.pos..]
            .iter()
            .position(|&x| x == b'}')
            .ok_or_else(|| self.err("bad literal"))?;
        let digits = std::str::from_utf8(&self.b[self.pos + 1..self.pos + close])
            .map_err(|_| self.err("bad literal"))?;
        let len: usize = digits
            .trim_end_matches('+')
            .parse()
            .map_err(|_| self.err("bad literal length"))?;
        self.pos += close + 1;
        if self.b[self.pos..].starts_with(b"\r\n") {
            self.pos += 2;
        } else if self.b[self.pos..].starts_with(b"\n") {
            self.pos += 1;
        }
        let end = self.pos + len;
        if end > self.b.len() {
            return Err(self.err("short literal"));
        }
        let out = self.b[self.pos..end].to_vec();
        self.pos = end;
        Ok(out)
    }

    /// Any value: list, string, literal, NIL, number or atom.
    pub fn value(&mut self) -> io::Result<Value> {
        self.skip_spaces();
        match self.peek() {
            None => Err(self.err("expected a value")),
            Some(b'(') => {
                self.pos += 1;
                let mut items = Vec::new();
                loop {
                    self.skip_spaces();
                    match self.peek() {
                        None => return Err(self.err("unclosed list")),
                        Some(b')') => {
                            self.pos += 1;
                            return Ok(Value::List(items));
                        }
                        _ => items.push(self.value()?),
                    }
                }
            }
            Some(b'"') => Ok(Value::Str(self.quoted()?)),
            Some(b'{') => Ok(Value::Str(self.literal()?)),
            Some(_) => {
                let a = self.atom()?;
                if a.eq_ignore_ascii_case("NIL") {
                    Ok(Value::Nil)
                } else if !a.is_empty() && a.bytes().all(|b| b.is_ascii_digit()) {
                    Ok(a.parse().map(Value::Num).unwrap_or(Value::Atom(a)))
                } else {
                    Ok(Value::Atom(a))
                }
            }
        }
    }
}

/// Status of a tagged or untagged status response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ok,
    No,
    Bad,
    Bye,
    Preauth,
}

/// A parsed response.
#[derive(Clone, Debug, PartialEq)]
pub enum Response {
    Tagged {
        tag: String,
        status: Status,
        code: Option<String>,
        text: String,
    },
    Continue(String),
    Status {
        status: Status,
        code: Option<String>,
        text: String,
    },
    Exists(u32),
    Expunge(u32),
    List {
        flags: Vec<String>,
        name: Vec<u8>,
    },
    Search(Vec<u32>),
    Fetch {
        seq: u32,
        /// Upper-case item names without a partial origin (`BODY[1.1]`, `BODY[HEADER.FIELDS (FROM)]`, `UID`).
        items: Vec<(String, Value)>,
    },
    Capability(Vec<String>),
    Other,
}

fn status_of(word: &str) -> Option<Status> {
    match word.to_ascii_uppercase().as_str() {
        "OK" => Some(Status::Ok),
        "NO" => Some(Status::No),
        "BAD" => Some(Status::Bad),
        "BYE" => Some(Status::Bye),
        "PREAUTH" => Some(Status::Preauth),
        _ => None,
    }
}

/// `[CODE ...] text` after a status word.
fn code_and_text(rest: &[u8]) -> (Option<String>, String) {
    let s = String::from_utf8_lossy(rest).trim_start().to_string();
    if let Some(inner) = s.strip_prefix('[') {
        if let Some(close) = inner.find(']') {
            return (
                Some(inner[..close].to_string()),
                inner[close + 1..].trim().to_string(),
            );
        }
    }
    (None, s)
}

/// The item name of a FETCH response as used for lookups: upper case, partial origin removed.
pub fn fetch_key(raw: &str) -> String {
    let mut k = raw.to_ascii_uppercase();
    if k.ends_with('>') {
        if let Some(i) = k.rfind('<') {
            k.truncate(i);
        }
    }
    k
}

pub fn parse(line: &[u8]) -> io::Result<Response> {
    let mut p = Parser::new(line);
    if line.starts_with(b"+") {
        return Ok(Response::Continue(
            String::from_utf8_lossy(&line[1..]).trim().to_string(),
        ));
    }
    let tag = p.atom()?;
    p.skip_spaces();
    if tag != "*" {
        let word = p.atom()?;
        let status = status_of(&word).ok_or_else(|| p.err("unknown tagged status"))?;
        let (code, text) = code_and_text(p.rest());
        return Ok(Response::Tagged {
            tag,
            status,
            code,
            text,
        });
    }
    let first = p.atom()?;
    if let Some(status) = status_of(&first) {
        let (code, text) = code_and_text(p.rest());
        return Ok(Response::Status { status, code, text });
    }
    if first.bytes().all(|b| b.is_ascii_digit()) {
        let n: u32 = first.parse().map_err(|_| p.err("bad number"))?;
        p.skip_spaces();
        let word = p.atom()?.to_ascii_uppercase();
        return Ok(match word.as_str() {
            "EXISTS" => Response::Exists(n),
            "EXPUNGE" => Response::Expunge(n),
            "FETCH" => {
                let Value::List(list) = p.value()? else {
                    return Err(p.err("FETCH without a list"));
                };
                let mut items = Vec::new();
                let mut it = list.into_iter();
                while let Some(k) = it.next() {
                    let key = match k {
                        Value::Atom(a) => fetch_key(&a),
                        other => {
                            return Err(io::Error::new(
                                io::ErrorKind::InvalidData,
                                format!("unexpected FETCH item name {other:?}"),
                            ));
                        }
                    };
                    let v = it.next().unwrap_or(Value::Nil);
                    items.push((key, v));
                }
                Response::Fetch { seq: n, items }
            }
            _ => Response::Other,
        });
    }
    match first.to_ascii_uppercase().as_str() {
        "LIST" | "XLIST" => {
            let flags = match p.value()? {
                Value::List(v) => v.iter().filter_map(Value::text).collect(),
                _ => Vec::new(),
            };
            let _delimiter = p.value()?;
            let name = match p.value()? {
                Value::Str(b) => b,
                Value::Atom(a) => a.into_bytes(),
                Value::Num(n) => n.to_string().into_bytes(),
                _ => Vec::new(),
            };
            Ok(Response::List { flags, name })
        }
        "SEARCH" => {
            let mut uids = Vec::new();
            loop {
                p.skip_spaces();
                if p.at_end() {
                    break;
                }
                // anything else, e.g. a MODSEQ list, is skipped
                if let Value::Num(n) = p.value()? {
                    uids.push(n as u32);
                }
            }
            Ok(Response::Search(uids))
        }
        "CAPABILITY" => Ok(Response::Capability(
            String::from_utf8_lossy(p.rest())
                .split_whitespace()
                .map(str::to_ascii_uppercase)
                .collect(),
        )),
        _ => Ok(Response::Other),
    }
}

/// A string as an IMAP quoted string. None when it cannot be quoted (CR, LF or NUL).
pub fn quote(s: &str) -> Option<String> {
    if s.bytes().any(|b| matches!(b, b'\r' | b'\n' | 0)) {
        return None;
    }
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        if c == '"' || c == '\\' {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    Some(out)
}

/// Decodes a mailbox name in modified UTF-7 (RFC 3501 5.1.3) for display; undecodable parts stay as they are.
pub fn decode_mutf7(name: &[u8]) -> String {
    let s = String::from_utf8_lossy(name);
    let mut out = String::new();
    let mut rest: &str = &s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let Some(end) = after.find('-') else {
            out.push_str(&rest[i..]);
            return out;
        };
        let enc = &after[..end];
        if enc.is_empty() {
            out.push('&');
        } else {
            let b64 = enc.replace(',', "/");
            use base64::Engine;
            match base64::engine::general_purpose::STANDARD_NO_PAD.decode(b64.as_bytes()) {
                Ok(bytes) if bytes.len() % 2 == 0 => {
                    let units: Vec<u16> = bytes
                        .chunks(2)
                        .map(|c| u16::from_be_bytes([c[0], c[1]]))
                        .collect();
                    out.push_str(&String::from_utf16_lossy(&units));
                }
                _ => {
                    out.push('&');
                    out.push_str(enc);
                    out.push('-');
                }
            }
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn reads_literals_inline() {
        let data = b"* 1 FETCH (UID 5 BODY[]<0> {5}\r\nab\r\nc)\r\na1 OK done\r\n".to_vec();
        let mut r = tokio::io::BufReader::new(&data[..]);
        let first = read_response(&mut r).await.unwrap();
        assert_eq!(first, b"* 1 FETCH (UID 5 BODY[]<0> {5}\r\nab\r\nc)");
        let Response::Fetch { seq, items } = parse(&first).unwrap() else {
            panic!()
        };
        assert_eq!(seq, 1);
        assert_eq!(items[0], ("UID".to_string(), Value::Num(5)));
        assert_eq!(
            items[1],
            ("BODY[]".to_string(), Value::Str(b"ab\r\nc".to_vec()))
        );
        let second = read_response(&mut r).await.unwrap();
        assert_eq!(
            parse(&second).unwrap(),
            Response::Tagged {
                tag: "a1".into(),
                status: Status::Ok,
                code: None,
                text: "done".into()
            }
        );
        assert!(read_response(&mut r).await.is_err());
    }

    #[test]
    fn parses_fetch_items_list_and_search() {
        let line = br#"* 3 FETCH (UID 7 X-GM-LABELS ("\\Inbox" \Sent Hello) INTERNALDATE "04-Dec-2026 15:59:58 +0000" BODY[HEADER.FIELDS (FROM SUBJECT)] "From: a\r\n\r\n" BODY[1.1.MIME] NIL)"#;
        let Response::Fetch { items, .. } = parse(line).unwrap() else {
            panic!()
        };
        let keys: Vec<&str> = items.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(
            keys,
            [
                "UID",
                "X-GM-LABELS",
                "INTERNALDATE",
                "BODY[HEADER.FIELDS (FROM SUBJECT)]",
                "BODY[1.1.MIME]"
            ]
        );
        let labels: Vec<String> = items[1]
            .1
            .as_list()
            .unwrap()
            .iter()
            .filter_map(Value::text)
            .collect();
        assert_eq!(labels, ["\\Inbox", "\\Sent", "Hello"]);
        assert_eq!(items[4].1, Value::Nil);

        let Response::List { flags, name } =
            parse(br#"* LIST (\HasNoChildren \All) "/" "[Gmail]/All Mail""#).unwrap()
        else {
            panic!()
        };
        assert_eq!(flags, ["\\HasNoChildren", "\\All"]);
        assert_eq!(name, b"[Gmail]/All Mail");
        let Response::List { name, .. } = parse(br#"* LIST (\Junk) "/" [Gmail]/Spam"#).unwrap()
        else {
            panic!()
        };
        assert_eq!(name, b"[Gmail]/Spam");
        assert_eq!(
            parse(b"* SEARCH 1 2 30").unwrap(),
            Response::Search(vec![1, 2, 30])
        );
        assert_eq!(parse(b"* SEARCH").unwrap(), Response::Search(vec![]));
        assert_eq!(parse(b"* 12 EXISTS").unwrap(), Response::Exists(12));
        assert_eq!(
            parse(b"* OK [UIDVALIDITY 7] UIDs valid").unwrap(),
            Response::Status {
                status: Status::Ok,
                code: Some("UIDVALIDITY 7".into()),
                text: "UIDs valid".into()
            }
        );
        assert_eq!(
            parse(b"+ idling").unwrap(),
            Response::Continue("idling".into())
        );
    }

    #[test]
    fn quoting_and_mutf7() {
        assert_eq!(quote("a\"b\\c").unwrap(), r#""a\"b\\c""#);
        assert_eq!(quote("a\r\nb"), None);
        assert_eq!(decode_mutf7(b"[Gmail]/Entw&APw-rfe"), "[Gmail]/Entwürfe");
        assert_eq!(decode_mutf7(b"A &- B"), "A & B");
        assert_eq!(decode_mutf7(b"&ZeVnLIqe-"), "日本語");
    }
}
