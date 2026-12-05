//! A fake Gmail IMAP server on 127.0.0.1 (plain TCP), a Rust port of companion/bench/fake-imap.js that speaks the
//! protocol itself: LOGIN, LIST with special-use flags, EXAMINE, UID SEARCH X-GM-RAW, UID FETCH with
//! BODYSTRUCTURE, HEADER.FIELDS, BODY[n], BODY[n.MIME], BODY[TEXT], BODY[n.HEADER], partial fetches <0.max> and
//! X-GM-LABELS, NOOP, IDLE. It counts the bytes of the literals and BODYSTRUCTUREs it sends, so a test can tell
//! what a real server would have sent, and it can refuse or cut body fetches to test the retries.
#![allow(dead_code)]

use std::sync::{Arc, Mutex};

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::broadcast;

const NL: u8 = 10;

// ----------------------------------------------------------------------------------------------- MIME parsing

fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).position(|w| w == n)
}

fn split_header(buf: &[u8]) -> (Vec<u8>, Vec<u8>) {
    if let Some(i) = find(buf, b"\r\n\r\n") {
        return (buf[..i + 4].to_vec(), buf[i + 4..].to_vec());
    }
    if let Some(i) = find(buf, b"\n\n") {
        return (buf[..i + 2].to_vec(), buf[i + 2..].to_vec());
    }
    (buf.to_vec(), Vec::new())
}

/// Header fields: (lower-case name, raw text with folded lines and line end).
fn fields(header: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    let mut start = 0;
    let mut i = 0;
    let mut raws: Vec<&[u8]> = Vec::new();
    while i < header.len() {
        if header[i] == b'\n' && !matches!(header.get(i + 1), Some(b' ' | b'\t')) {
            raws.push(&header[start..=i]);
            start = i + 1;
        }
        i += 1;
    }
    if start < header.len() {
        raws.push(&header[start..]);
    }
    for raw in raws {
        let colon = raw.iter().position(|&b| b == b':');
        if let Some(c) = colon {
            let name = String::from_utf8_lossy(&raw[..c])
                .trim()
                .to_ascii_lowercase();
            if !name.is_empty() && !name.contains(char::is_whitespace) {
                out.push((name, raw.to_vec()));
            }
        }
    }
    out
}

fn header_value(header: &[u8], name: &str) -> String {
    fields(header)
        .into_iter()
        .find(|(n, _)| n == name)
        .map(|(_, raw)| {
            let c = raw.iter().position(|&b| b == b':').unwrap();
            let v: String = raw[c + 1..].iter().map(|&b| b as char).collect();
            v.replace("\r\n ", " ")
                .replace("\r\n\t", " ")
                .replace("\n ", " ")
                .replace("\n\t", " ")
                .trim()
                .to_string()
        })
        .unwrap_or_default()
}

/// "text/plain; charset=utf-8; name=\"a b\"" -> ("text/plain", [("charset","utf-8"), ("name","a b")])
fn parse_structured(value: &str) -> (String, Vec<(String, String)>) {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in value.chars() {
        if c == '"' {
            quoted = !quoted;
        }
        if c == ';' && !quoted {
            parts.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    parts.push(cur);
    let head = parts[0].trim().to_ascii_lowercase();
    let mut params = Vec::new();
    for p in &parts[1..] {
        if let Some((k, v)) = p.split_once('=') {
            let k = k.trim().to_ascii_lowercase();
            let v = v.trim();
            let v = if let Some(inner) = v.strip_prefix('"') {
                let inner = inner.strip_suffix('"').unwrap_or(inner);
                let mut out = String::new();
                let mut esc = false;
                for c in inner.chars() {
                    if esc {
                        out.push(c);
                        esc = false;
                    } else if c == '\\' {
                        esc = true;
                    } else {
                        out.push(c);
                    }
                }
                out
            } else {
                v.split_whitespace().next().unwrap_or("").to_string()
            };
            params.push((k, v));
        }
    }
    (head, params)
}

#[derive(Debug)]
pub struct Entity {
    header: Vec<u8>,
    body: Vec<u8>,
    type_: String,
    params: Vec<(String, String)>,
    encoding: String,
    disposition: Option<(String, Vec<(String, String)>)>,
    children: Option<Vec<Entity>>,
    embedded: Option<Box<Entity>>,
}

pub fn parse_entity(buf: &[u8], default_type: &str) -> Entity {
    let (header, body) = split_header(buf);
    let ct = header_value(&header, "content-type");
    let (mut type_, params) = parse_structured(if ct.is_empty() { default_type } else { &ct });
    if type_.is_empty() {
        type_ = default_type.into();
    }
    let cd = header_value(&header, "content-disposition");
    let enc = header_value(&header, "content-transfer-encoding");
    let mut e = Entity {
        header,
        body,
        type_,
        params,
        encoding: if enc.is_empty() {
            "7bit".into()
        } else {
            enc.to_ascii_lowercase()
        },
        disposition: (!cd.is_empty()).then(|| parse_structured(&cd)),
        children: None,
        embedded: None,
    };
    let boundary = e
        .params
        .iter()
        .find(|(k, _)| k == "boundary")
        .map(|(_, v)| v.clone());
    if e.type_.starts_with("multipart/") {
        if let Some(b) = boundary {
            let child_type = if e.type_ == "multipart/digest" {
                "message/rfc822"
            } else {
                "text/plain"
            };
            e.children = Some(
                split_multipart(&e.body, &b)
                    .into_iter()
                    .map(|p| parse_entity(&p, child_type))
                    .collect(),
            );
        }
    } else if e.type_ == "message/rfc822" {
        e.embedded = Some(Box::new(parse_entity(&e.body, "text/plain")));
    }
    e
}

fn split_multipart(body: &[u8], boundary: &str) -> Vec<Vec<u8>> {
    let delim = format!("--{boundary}").into_bytes();
    let nl_delim = [b"\n".as_slice(), &delim].concat();
    let mut parts = Vec::new();
    let mut pos = if body.starts_with(&delim) {
        0
    } else {
        match find(body, &nl_delim) {
            Some(i) => i + 1,
            None => return parts,
        }
    };
    loop {
        let end_marker = [delim.as_slice(), b"--"].concat();
        let line_end = body[pos..]
            .iter()
            .position(|&b| b == b'\n')
            .map(|i| i + pos);
        if body[pos..].starts_with(&end_marker) || line_end.is_none() {
            break;
        }
        let start = line_end.unwrap() + 1;
        let Some(next) = find(&body[start..], &nl_delim).map(|i| i + start) else {
            break;
        };
        let end = if next > 0 && body[next - 1] == b'\r' {
            next - 1
        } else {
            next
        };
        parts.push(body[start..end.max(start)].to_vec());
        pos = next + 1;
    }
    parts
}

fn q(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn param_list(p: &[(String, String)]) -> String {
    if p.is_empty() {
        return "NIL".into();
    }
    let items: Vec<String> = p
        .iter()
        .map(|(k, v)| format!("{} {}", q(&k.to_uppercase()), q(v)))
        .collect();
    format!("({})", items.join(" "))
}

fn disposition(e: &Entity) -> String {
    match &e.disposition {
        None => "NIL".into(),
        Some((v, p)) => format!("({} {})", q(&v.to_uppercase()), param_list(p)),
    }
}

/// The entity as an IMAP BODYSTRUCTURE.
pub fn structure(e: &Entity) -> String {
    let (ty, sub) = e.type_.split_once('/').unwrap_or((&e.type_, ""));
    if let Some(children) = &e.children {
        let inner: String = children.iter().map(structure).collect();
        return format!(
            "({inner} {} {} {} NIL NIL)",
            q(&sub.to_uppercase()),
            param_list(&e.params),
            disposition(e)
        );
    }
    let lines = e.body.iter().filter(|&&b| b == b'\n').count();
    let base = format!(
        "({} {} {} NIL NIL {} {}",
        q(&ty.to_uppercase()),
        q(&sub.to_uppercase()),
        param_list(&e.params),
        q(&e.encoding.to_uppercase()),
        e.body.len()
    );
    let middle = if let Some(emb) = &e.embedded {
        format!(
            " (NIL NIL NIL NIL NIL NIL NIL NIL NIL NIL) {} {lines}",
            structure(emb)
        )
    } else if ty == "text" {
        format!(" {lines}")
    } else {
        String::new()
    };
    format!("{base}{middle} NIL {} NIL NIL)", disposition(e))
}

fn resolve<'a>(root: &'a Entity, numbers: &[usize]) -> Option<&'a Entity> {
    let mut cur = root;
    for &n in numbers {
        if let Some(emb) = &cur.embedded {
            cur = emb;
        }
        if let Some(children) = &cur.children {
            cur = children.get(n.checked_sub(1)?)?;
        } else if n != 1 {
            return None;
        }
    }
    Some(cur)
}

/// BODY[section] of a message, or None.
fn section(root: &Entity, raw: &[u8], key: &str) -> Option<Vec<u8>> {
    let k = key.to_uppercase();
    match k.as_str() {
        "" => return Some(raw.to_vec()),
        "HEADER" => return Some(root.header.clone()),
        "TEXT" => return Some(root.body.clone()),
        _ => {}
    }
    let (nums, suffix) = match k.rsplit_once('.') {
        Some((n, s)) if ["MIME", "HEADER", "TEXT"].contains(&s) => {
            (n.to_string(), Some(s.to_string()))
        }
        _ => (k.clone(), None),
    };
    let numbers: Vec<usize> = nums
        .split('.')
        .map(|n| n.parse().ok())
        .collect::<Option<_>>()?;
    let e = resolve(root, &numbers)?;
    match suffix.as_deref() {
        Some("MIME") => Some(e.header.clone()),
        Some("HEADER") => e.embedded.as_ref().map(|x| x.header.clone()),
        Some("TEXT") => e.embedded.as_ref().map(|x| x.body.clone()),
        _ => Some(e.body.clone()),
    }
}

fn header_fields(root: &Entity, names: &[String]) -> Vec<u8> {
    let want: Vec<String> = names.iter().map(|n| n.to_ascii_lowercase()).collect();
    let mut out: Vec<u8> = fields(&root.header)
        .into_iter()
        .filter(|(n, _)| want.contains(n))
        .flat_map(|(_, raw)| raw)
        .collect();
    out.extend_from_slice(b"\r\n");
    out
}

// --------------------------------------------------------------------------------------------------- server

pub struct Msg {
    pub uid: u32,
    pub source: Arc<Vec<u8>>,
    pub labels: Vec<String>,
    pub internal_date: i64,
    parsed: Option<Arc<Entity>>,
}

pub struct Folder {
    pub path: String,
    pub special_use: String,
    pub uid_validity: u32,
    pub uid_next: u32,
    pub messages: Vec<Msg>,
    pub listed: bool,
}

#[derive(Clone, Debug)]
pub struct FetchLog {
    pub folder: String,
    pub range: String,
    pub items: String,
}

impl FetchLog {
    /// The body sections asked for (`1.1`, `1.1.MIME`), sorted.
    pub fn body_keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = tokens(&self.items)
            .into_iter()
            .filter(|t| {
                t.starts_with("BODY.PEEK[")
                    && !t.starts_with("BODY.PEEK[HEADER.FIELDS")
                    && !t.starts_with("BODY.PEEK[]")
            })
            .map(|t| t["BODY.PEEK[".len()..t.find(']').unwrap()].to_string())
            .collect();
        keys.sort();
        keys
    }

    pub fn has_body_parts(&self) -> bool {
        self.items.contains("HEADER.FIELDS")
    }

    /// The maxLength of the whole-message item (`BODY.PEEK[]<0.n>`), if asked for.
    pub fn source_max(&self) -> Option<usize> {
        let i = self.items.find("BODY.PEEK[]<0.")?;
        let rest = &self.items[i + "BODY.PEEK[]<0.".len()..];
        rest[..rest.find('>')?].parse().ok()
    }

    /// The partial items as (section, max).
    pub fn partials(&self) -> Vec<(String, usize)> {
        tokens(&self.items)
            .into_iter()
            .filter_map(|t| {
                let inner = t.strip_prefix("BODY.PEEK[")?;
                let close = inner.find(']')?;
                let key = inner[..close].to_string();
                let max = inner[close + 1..]
                    .strip_prefix("<0.")?
                    .strip_suffix('>')?
                    .parse()
                    .ok()?;
                (!key.is_empty()).then_some((key, max))
            })
            .collect()
    }
}

/// Splits a FETCH item list on spaces outside brackets.
fn tokens(items: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0;
    for c in items.chars() {
        match c {
            '[' => {
                depth += 1;
                cur.push(c)
            }
            ']' => {
                depth -= 1;
                cur.push(c)
            }
            ' ' if depth == 0 => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub struct Inner {
    pub folders: Vec<Folder>,
    pub bytes_sent: usize,
    pub fetches: Vec<FetchLog>,
    /// The next n fetches with body sections are refused with NO.
    pub refuse_body_fetches: usize,
    /// The next n fetches with body sections close the connection instead of answering.
    pub drop_body_fetches: usize,
    /// .MIME sections are answered with an empty string.
    pub empty_mime: bool,
    /// The password LOGIN accepts (None: any).
    pub password: Option<String>,
    pub logins: usize,
}

#[derive(Clone)]
pub struct FakeGmail {
    pub inner: Arc<Mutex<Inner>>,
    pub port: u16,
    delivered: broadcast::Sender<String>,
}

pub fn imap_date(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .unwrap()
        .format("%d-%b-%Y %H:%M:%S +0000")
        .to_string()
}

impl FakeGmail {
    pub async fn start() -> FakeGmail {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let folder = |path: &str, su: &str| Folder {
            path: path.into(),
            special_use: su.into(),
            uid_validity: 7,
            uid_next: 1,
            messages: Vec::new(),
            listed: true,
        };
        let inner = Arc::new(Mutex::new(Inner {
            folders: vec![
                folder("[Gmail]/All Mail", "\\All"),
                folder("[Gmail]/Spam", "\\Junk"),
            ],
            bytes_sent: 0,
            fetches: Vec::new(),
            refuse_body_fetches: 0,
            drop_body_fetches: 0,
            empty_mime: false,
            password: None,
            logins: 0,
        }));
        let (delivered, _) = broadcast::channel(64);
        let server = FakeGmail {
            inner,
            port,
            delivered,
        };
        let s = server.clone();
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    continue;
                };
                let s = s.clone();
                tokio::spawn(async move {
                    let _ = s.session(stream).await;
                });
            }
        });
        server
    }

    pub fn endpoint(&self) -> codehop_companion::sources::net::Endpoint {
        codehop_companion::sources::net::Endpoint::Plain {
            host: "127.0.0.1".into(),
            port: self.port,
        }
    }

    /// Adds a message without telling the clients. Returns its UID.
    pub fn add(&self, special_use: &str, raw: &[u8], labels: &[&str], internal_date: i64) -> u32 {
        let mut g = self.inner.lock().unwrap();
        let f = g
            .folders
            .iter_mut()
            .find(|f| f.special_use == special_use)
            .unwrap();
        let uid = f.uid_next;
        f.uid_next += 1;
        f.messages.push(Msg {
            uid,
            source: Arc::new(raw.to_vec()),
            labels: labels.iter().map(|s| s.to_string()).collect(),
            internal_date,
            parsed: None,
        });
        uid
    }

    pub fn add_now(&self, special_use: &str, raw: &[u8]) -> u32 {
        self.add(
            special_use,
            raw,
            &["\\Inbox"],
            codehop_companion::util::now_ms(),
        )
    }

    /// Adds a message and lets the clients that have the folder open know (EXISTS).
    pub fn deliver(&self, special_use: &str, raw: &[u8], labels: &[&str]) -> u32 {
        let uid = self.add(special_use, raw, labels, codehop_companion::util::now_ms());
        let _ = self.delivered.send(special_use.to_string());
        uid
    }

    pub fn reset_counters(&self) {
        let mut g = self.inner.lock().unwrap();
        g.bytes_sent = 0;
        g.fetches.clear();
    }

    pub fn bytes_sent(&self) -> usize {
        self.inner.lock().unwrap().bytes_sent
    }

    pub fn fetches(&self) -> Vec<FetchLog> {
        self.inner.lock().unwrap().fetches.clone()
    }

    fn count(&self, su: &str) -> usize {
        let g = self.inner.lock().unwrap();
        g.folders
            .iter()
            .find(|f| f.special_use == su)
            .map_or(0, |f| f.messages.len())
    }

    async fn session(&self, stream: TcpStream) -> std::io::Result<()> {
        let (r, mut w) = stream.into_split();
        let mut r = BufReader::new(r);
        let mut delivered = self.delivered.subscribe();
        w.write_all(b"* OK [CAPABILITY IMAP4rev1 IDLE X-GM-EXT-1] Gimap ready\r\n")
            .await?;
        let mut folder: Option<String> = None;
        let mut known = 0usize;
        let mut line: Vec<u8> = Vec::new();
        loop {
            line.clear();
            if r.read_until(NL, &mut line).await? == 0 {
                return Ok(());
            }
            let l = String::from_utf8_lossy(&line).trim_end().to_string();
            let (tag, rest) = l.split_once(' ').unwrap_or((&l, ""));
            let (cmd, args) = rest.split_once(' ').unwrap_or((rest, ""));
            let cmd = cmd.to_ascii_uppercase();
            let mut out: Vec<u8> = Vec::new();
            match cmd.as_str() {
                "CAPABILITY" => {
                    out.extend_from_slice(b"* CAPABILITY IMAP4rev1 IDLE X-GM-EXT-1\r\n")
                }
                "LOGIN" => {
                    let pass = args
                        .rsplit_once(' ')
                        .map(|(_, p)| p.trim_matches('"').to_string())
                        .unwrap_or_default();
                    let refused = {
                        let mut g = self.inner.lock().unwrap();
                        g.logins += 1;
                        g.password.as_ref().is_some_and(|p| *p != pass)
                    };
                    if refused {
                        w.write_all(
                            format!(
                                "{tag} NO [AUTHENTICATIONFAILED] Invalid credentials (Failure)\r\n"
                            )
                            .as_bytes(),
                        )
                        .await?;
                        continue;
                    }
                }
                "LIST" => {
                    let g = self.inner.lock().unwrap();
                    out.extend_from_slice(b"* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n");
                    for f in g.folders.iter().filter(|f| f.listed) {
                        out.extend_from_slice(
                            format!(
                                "* LIST (\\HasNoChildren {}) \"/\" {}\r\n",
                                f.special_use,
                                q(&f.path)
                            )
                            .as_bytes(),
                        );
                    }
                }
                "EXAMINE" | "SELECT" => {
                    let path = args.trim().trim_matches('"').to_string();
                    let found = {
                        let g = self.inner.lock().unwrap();
                        g.folders.iter().find(|f| f.path == path).map(|f| {
                            (
                                f.special_use.clone(),
                                f.messages.len(),
                                f.uid_validity,
                                f.uid_next,
                            )
                        })
                    };
                    let Some((su, n, validity, next)) = found else {
                        w.write_all(format!("{tag} NO no such mailbox\r\n").as_bytes())
                            .await?;
                        continue;
                    };
                    folder = Some(su);
                    known = n;
                    out.extend_from_slice(
                        format!(
                            "* FLAGS (\\Answered \\Flagged \\Draft \\Deleted \\Seen)\r\n* {n} EXISTS\r\n* OK [UIDVALIDITY {validity}] UIDs valid.\r\n* OK [UIDNEXT {next}] Predicted next UID.\r\n"
                        )
                        .as_bytes(),
                    );
                }
                "NOOP" => {}
                "LOGOUT" => {
                    w.write_all(
                        format!("* BYE LOGOUT Requested\r\n{tag} OK 73 good day (Success)\r\n")
                            .as_bytes(),
                    )
                    .await?;
                    return Ok(());
                }
                "IDLE" => {
                    w.write_all(b"+ idling\r\n").await?;
                    let su = folder.clone().unwrap_or_default();
                    line.clear();
                    loop {
                        tokio::select! {
                            r = r.read_until(NL, &mut line) => {
                                if r? == 0 { return Ok(()); }
                                if line.last() != Some(&NL) { continue; }
                                if String::from_utf8_lossy(&line).trim_end().eq_ignore_ascii_case("DONE") { break; }
                                line.clear();
                            }
                            d = delivered.recv() => {
                                if d.is_ok_and(|f| f == su) {
                                    let n = self.count(&su);
                                    if n != known {
                                        known = n;
                                        w.write_all(format!("* {n} EXISTS\r\n").as_bytes()).await?;
                                    }
                                }
                            }
                        }
                    }
                }
                "UID" => {
                    let (sub, rest) = args.split_once(' ').unwrap_or((args, ""));
                    let su = folder.clone().unwrap_or_default();
                    match sub.to_ascii_uppercase().as_str() {
                        "SEARCH" => {
                            let after: i64 = rest
                                .split("after:")
                                .nth(1)
                                .and_then(|x| x.trim_matches('"').split('"').next()?.parse().ok())
                                .unwrap_or(0);
                            let g = self.inner.lock().unwrap();
                            let f = g.folders.iter().find(|f| f.special_use == su).unwrap();
                            let uids: Vec<String> = f
                                .messages
                                .iter()
                                .filter(|m| m.internal_date / 1000 > after)
                                .map(|m| m.uid.to_string())
                                .collect();
                            out.extend_from_slice(
                                format!("* SEARCH {}\r\n", uids.join(" "))
                                    .trim_end()
                                    .as_bytes(),
                            );
                            out.extend_from_slice(b"\r\n");
                        }
                        "FETCH" => {
                            let (range, items) = rest.split_once(' ').unwrap_or((rest, ""));
                            let items = items
                                .trim()
                                .trim_start_matches('(')
                                .trim_end_matches(')')
                                .to_string();
                            match self.fetch(&su, range, &items) {
                                Fetched::Rows(rows) => out.extend_from_slice(&rows),
                                Fetched::Refuse => {
                                    w.write_all(
                                        format!(
                                            "{tag} NO [UNAVAILABLE] Temporary System Error\r\n"
                                        )
                                        .as_bytes(),
                                    )
                                    .await?;
                                    continue;
                                }
                                Fetched::Drop => return Ok(()),
                            }
                        }
                        _ => {
                            w.write_all(format!("{tag} BAD unknown UID command\r\n").as_bytes())
                                .await?;
                            continue;
                        }
                    }
                }
                _ => {
                    w.write_all(format!("{tag} BAD unknown command\r\n").as_bytes())
                        .await?;
                    continue;
                }
            }
            if let Some(su) = &folder {
                let n = self.count(su);
                if n != known {
                    known = n;
                    out.extend_from_slice(format!("* {n} EXISTS\r\n").as_bytes());
                }
            }
            out.extend_from_slice(format!("{tag} OK Success\r\n").as_bytes());
            w.write_all(&out).await?;
        }
    }

    fn fetch(&self, su: &str, range: &str, items: &str) -> Fetched {
        let mut g = self.inner.lock().unwrap();
        g.fetches.push(FetchLog {
            folder: su.to_string(),
            range: range.to_string(),
            items: items.to_string(),
        });
        let wants_body = items.contains("HEADER.FIELDS")
            || (items.contains("BODY.PEEK[]") && !items.contains("BODYSTRUCTURE"));
        if wants_body && g.drop_body_fetches > 0 {
            g.drop_body_fetches -= 1;
            return Fetched::Drop;
        }
        if wants_body && g.refuse_body_fetches > 0 {
            g.refuse_body_fetches -= 1;
            return Fetched::Refuse;
        }
        let empty_mime = g.empty_mime;
        let toks = tokens(items);
        let Inner {
            folders,
            bytes_sent,
            ..
        } = &mut *g;
        let f = folders.iter_mut().find(|f| f.special_use == su).unwrap();
        let selected: Vec<usize> = select(&f.messages, range);
        let mut out = Vec::new();
        for idx in selected {
            let seq = idx + 1;
            let m = &mut f.messages[idx];
            if m.parsed.is_none() {
                m.parsed = Some(Arc::new(parse_entity(&m.source, "text/plain")));
            }
            let parsed = m.parsed.clone().unwrap();
            let mut row: Vec<u8> = format!("* {seq} FETCH (UID {}", m.uid).into_bytes();
            let literal = |row: &mut Vec<u8>, name: &str, data: &[u8], sent: &mut usize| {
                *sent += data.len();
                row.extend_from_slice(format!(" {name} {{{}}}\r\n", data.len()).as_bytes());
                row.extend_from_slice(data);
            };
            for t in &toks {
                let up = t.to_ascii_uppercase();
                if up == "UID" {
                    continue;
                } else if up == "X-GM-LABELS" {
                    let labels: Vec<String> = m.labels.iter().map(|l| q(l)).collect();
                    row.extend_from_slice(
                        format!(" X-GM-LABELS ({})", labels.join(" ")).as_bytes(),
                    );
                } else if up == "INTERNALDATE" {
                    row.extend_from_slice(
                        format!(" INTERNALDATE \"{}\"", imap_date(m.internal_date)).as_bytes(),
                    );
                } else if up == "BODYSTRUCTURE" {
                    let s = structure(&parsed);
                    *bytes_sent += s.len();
                    row.extend_from_slice(format!(" BODYSTRUCTURE {s}").as_bytes());
                } else if let Some(inner) = up.strip_prefix("BODY.PEEK[") {
                    let close = inner.find(']').unwrap();
                    let key = &t["BODY.PEEK[".len().."BODY.PEEK[".len() + close];
                    let partial = inner[close + 1..]
                        .strip_prefix("<0.")
                        .and_then(|x| x.strip_suffix('>'))
                        .and_then(|x| x.parse::<usize>().ok());
                    let ukey = key.to_ascii_uppercase();
                    let data = if let Some(names) = ukey.strip_prefix("HEADER.FIELDS (") {
                        let names: Vec<String> = names
                            .trim_end_matches(')')
                            .split(' ')
                            .map(str::to_string)
                            .collect();
                        Some(header_fields(&parsed, &names))
                    } else if empty_mime && ukey.ends_with(".MIME") {
                        Some(Vec::new())
                    } else {
                        section(&parsed, &m.source, &ukey)
                    };
                    let name = match partial {
                        Some(_) => format!("BODY[{key}]<0>"),
                        None => format!("BODY[{key}]"),
                    };
                    match data {
                        Some(d) => {
                            let d = match partial {
                                Some(max) => d[..d.len().min(max)].to_vec(),
                                None => d,
                            };
                            literal(&mut row, &name, &d, bytes_sent);
                        }
                        None => row.extend_from_slice(format!(" {name} NIL").as_bytes()),
                    }
                }
            }
            row.extend_from_slice(b")\r\n");
            out.extend_from_slice(&row);
        }
        Fetched::Rows(out)
    }
}

enum Fetched {
    Rows(Vec<u8>),
    Refuse,
    Drop,
}

fn select(msgs: &[Msg], range: &str) -> Vec<usize> {
    if let Some((lo, hi)) = range.split_once(':') {
        let lo: u32 = lo.parse().unwrap_or(0);
        let star = hi == "*";
        let hi: u32 = if star {
            u32::MAX
        } else {
            hi.parse().unwrap_or(0)
        };
        let hits: Vec<usize> = msgs
            .iter()
            .enumerate()
            .filter(|(_, m)| m.uid >= lo && m.uid <= hi)
            .map(|(i, _)| i)
            .collect();
        // "n:*" always matches the highest message, even when n is above it (RFC 3501); "n:m" has no such rule
        if hits.is_empty() && star && !msgs.is_empty() {
            return vec![msgs.len() - 1];
        }
        return hits;
    }
    let set: Vec<u32> = range.split(',').filter_map(|x| x.parse().ok()).collect();
    msgs.iter()
        .enumerate()
        .filter(|(_, m)| set.contains(&m.uid))
        .map(|(i, _)| i)
        .collect()
}
