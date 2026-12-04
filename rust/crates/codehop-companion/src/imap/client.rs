//! A small IMAP client over any byte stream: login, LIST, EXAMINE, UID SEARCH, UID FETCH, NOOP, IDLE, LOGOUT.

use std::fmt;
use std::io;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};

use super::proto::{self, Response, Status, Value};

/// How long one command may take before the connection counts as dead.
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug)]
pub enum ImapError {
    Io(io::Error),
    Timeout,
    /// A NO or BAD answer, with the response code (e.g. AUTHENTICATIONFAILED) and the server's text.
    Refused {
        status: Status,
        code: Option<String>,
        text: String,
    },
    Bye(String),
}

impl ImapError {
    /// The connection cannot be used any more (as opposed to a refused command).
    pub fn is_fatal(&self) -> bool {
        !matches!(self, ImapError::Refused { .. })
    }
}

impl fmt::Display for ImapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImapError::Io(e) => write!(f, "{e}"),
            ImapError::Timeout => f.write_str("the IMAP server did not answer in time"),
            ImapError::Refused { status, text, .. } => {
                let word = if *status == Status::Bad { "BAD" } else { "NO" };
                if text.is_empty() {
                    write!(f, "Command failed ({word})")
                } else {
                    write!(f, "{text}")
                }
            }
            ImapError::Bye(t) => write!(f, "Connection closed by the server: {t}"),
        }
    }
}

impl From<io::Error> for ImapError {
    fn from(e: io::Error) -> Self {
        ImapError::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, ImapError>;

/// A mailbox of LIST.
#[derive(Clone, Debug)]
pub struct Mailbox {
    pub flags: Vec<String>,
    /// As the server sent it (modified UTF-7), for EXAMINE.
    pub raw_name: Vec<u8>,
    /// Decoded, for display.
    pub name: String,
}

impl Mailbox {
    pub fn special_use(&self) -> Option<&str> {
        self.flags.iter().map(String::as_str).find(|f| {
            [
                "\\All",
                "\\Junk",
                "\\Sent",
                "\\Drafts",
                "\\Trash",
                "\\Archive",
                "\\Flagged",
            ]
            .iter()
            .any(|s| s.eq_ignore_ascii_case(f))
        })
    }
}

/// What EXAMINE reports.
#[derive(Clone, Debug, Default)]
pub struct Opened {
    pub uid_validity: Option<u32>,
    pub uid_next: Option<u32>,
    pub exists: Option<u32>,
}

/// One FETCH response, by item name.
#[derive(Clone, Debug, Default)]
pub struct FetchRow {
    pub seq: u32,
    pub items: Vec<(String, Value)>,
}

impl FetchRow {
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.items.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn get_prefix(&self, prefix: &str) -> Option<&Value> {
        self.items
            .iter()
            .find(|(k, _)| k.starts_with(prefix))
            .map(|(_, v)| v)
    }

    pub fn uid(&self) -> Option<u32> {
        self.get("UID").and_then(Value::as_num).map(|n| n as u32)
    }
}

pub trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}

/// An IMAP connection.
pub struct Client<S> {
    r: BufReader<S>,
    next_tag: u32,
    /// An untagged EXISTS arrived since the flag was last cleared.
    pub exists_seen: bool,
    pub capabilities: Vec<String>,
}

impl<S: AsyncRead + AsyncWrite + Unpin> Client<S> {
    /// Reads the greeting. A BYE greeting is an error.
    pub async fn connect(stream: S) -> Result<Client<S>> {
        let mut c = Client {
            r: BufReader::with_capacity(64 * 1024, stream),
            next_tag: 0,
            exists_seen: false,
            capabilities: Vec::new(),
        };
        let line = c.read_timeout(COMMAND_TIMEOUT).await?;
        match proto::parse(&line)? {
            Response::Status {
                status: Status::Ok | Status::Preauth,
                code,
                ..
            } => {
                if let Some(code) = code {
                    c.note_capabilities(&code);
                }
                Ok(c)
            }
            Response::Status {
                status: Status::Bye,
                text,
                ..
            } => Err(ImapError::Bye(text)),
            _ => Err(ImapError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                "not an IMAP greeting",
            ))),
        }
    }

    fn note_capabilities(&mut self, code: &str) {
        let mut words = code.split_whitespace();
        if words
            .next()
            .is_some_and(|w| w.eq_ignore_ascii_case("CAPABILITY"))
        {
            self.capabilities = words.map(str::to_ascii_uppercase).collect();
        }
    }

    async fn read_timeout(&mut self, t: Duration) -> Result<Vec<u8>> {
        match tokio::time::timeout(t, proto::read_response(&mut self.r)).await {
            Err(_) => Err(ImapError::Timeout),
            Ok(r) => Ok(r?),
        }
    }

    async fn write(&mut self, data: &[u8]) -> Result<()> {
        let s = self.r.get_mut();
        s.write_all(data).await?;
        s.flush().await?;
        Ok(())
    }

    fn tag(&mut self) -> String {
        self.next_tag += 1;
        format!("a{}", self.next_tag)
    }

    /// Handles an untagged response that arrived outside of what a command collects.
    fn note(&mut self, r: &Response) -> Result<()> {
        match r {
            Response::Exists(_) => self.exists_seen = true,
            Response::Capability(c) => self.capabilities = c.clone(),
            Response::Status {
                status: Status::Bye,
                text,
                ..
            } => return Err(ImapError::Bye(text.clone())),
            _ => {}
        }
        Ok(())
    }

    /// Sends a command (without tag) and collects the untagged responses until its tagged answer.
    pub async fn command(&mut self, cmd: &str, timeout: Duration) -> Result<Vec<Response>> {
        let tag = self.tag();
        self.write(format!("{tag} {cmd}\r\n").as_bytes()).await?;
        self.collect(&tag, timeout).await
    }

    async fn collect(&mut self, tag: &str, timeout: Duration) -> Result<Vec<Response>> {
        let deadline = tokio::time::Instant::now() + timeout;
        let mut out = Vec::new();
        loop {
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            let line = self.read_timeout(left).await?;
            let r = proto::parse(&line)?;
            match r {
                Response::Tagged {
                    tag: t,
                    status,
                    code,
                    text,
                } if t == tag => {
                    return match status {
                        Status::Ok => Ok(out),
                        _ => Err(ImapError::Refused { status, code, text }),
                    };
                }
                Response::Tagged { .. } => {}
                other => {
                    self.note(&other)?;
                    out.push(other);
                }
            }
        }
    }

    /// LOGIN with quoted strings.
    pub async fn login(&mut self, user: &str, pass: &str) -> Result<()> {
        let (Some(u), Some(p)) = (proto::quote(user), proto::quote(pass)) else {
            return Err(ImapError::Refused {
                status: Status::No,
                code: None,
                text: "user name or password contains a line break".into(),
            });
        };
        self.command(&format!("LOGIN {u} {p}"), COMMAND_TIMEOUT)
            .await
            .map(|_| ())
    }

    pub async fn list(&mut self) -> Result<Vec<Mailbox>> {
        let r = self.command("LIST \"\" \"*\"", COMMAND_TIMEOUT).await?;
        Ok(r.into_iter()
            .filter_map(|x| match x {
                Response::List { flags, name } => Some(Mailbox {
                    flags,
                    name: proto::decode_mutf7(&name),
                    raw_name: name,
                }),
                _ => None,
            })
            .collect())
    }

    /// EXAMINE: opens a mailbox read-only (nothing is marked as read).
    pub async fn examine(&mut self, raw_name: &[u8]) -> Result<Opened> {
        let name = String::from_utf8_lossy(raw_name);
        let q = proto::quote(&name).ok_or_else(|| ImapError::Refused {
            status: Status::No,
            code: None,
            text: "bad mailbox name".into(),
        })?;
        let r = self
            .command(&format!("EXAMINE {q}"), COMMAND_TIMEOUT)
            .await?;
        let mut o = Opened::default();
        for x in r {
            match x {
                Response::Exists(n) => o.exists = Some(n),
                Response::Status {
                    code: Some(code), ..
                } => {
                    let mut w = code.split_whitespace();
                    let key = w.next().unwrap_or("").to_ascii_uppercase();
                    let num = w.next().and_then(|n| n.parse::<u32>().ok());
                    match key.as_str() {
                        "UIDVALIDITY" => o.uid_validity = num,
                        "UIDNEXT" => o.uid_next = num,
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        // EXISTS while opening is the mailbox size, not a new message
        self.exists_seen = false;
        Ok(o)
    }

    /// `UID SEARCH <criteria>`; the criteria are sent as given.
    pub async fn uid_search(&mut self, criteria: &str) -> Result<Vec<u32>> {
        let r = self
            .command(&format!("UID SEARCH {criteria}"), COMMAND_TIMEOUT)
            .await?;
        Ok(r.into_iter()
            .flat_map(|x| match x {
                Response::Search(v) => v,
                _ => Vec::new(),
            })
            .collect())
    }

    /// `UID FETCH <set> (<items>)`; one row per message.
    pub async fn uid_fetch(
        &mut self,
        set: &str,
        items: &str,
        timeout: Duration,
    ) -> Result<Vec<FetchRow>> {
        let r = self
            .command(&format!("UID FETCH {set} ({items})"), timeout)
            .await?;
        Ok(r.into_iter()
            .filter_map(|x| match x {
                Response::Fetch { seq, items } => Some(FetchRow { seq, items }),
                _ => None,
            })
            .collect())
    }

    pub async fn noop(&mut self) -> Result<()> {
        self.command("NOOP", COMMAND_TIMEOUT).await.map(|_| ())
    }

    /// Starts IDLE and waits for the continuation. Returns the tag to finish it with [`Client::idle_done`].
    pub async fn idle_start(&mut self) -> Result<String> {
        let tag = self.tag();
        self.write(format!("{tag} IDLE\r\n").as_bytes()).await?;
        loop {
            let line = self.read_timeout(COMMAND_TIMEOUT).await?;
            match proto::parse(&line)? {
                Response::Continue(_) => return Ok(tag),
                Response::Tagged {
                    tag: t,
                    status,
                    code,
                    text,
                } if t == tag => {
                    return Err(match status {
                        Status::Ok => ImapError::Refused {
                            status: Status::No,
                            code,
                            text: "IDLE ended at once".into(),
                        },
                        _ => ImapError::Refused { status, code, text },
                    });
                }
                other => self.note(&other)?,
            }
        }
    }

    /// Waits until the server sends something (cancel safe: nothing is consumed). Errors when the stream ended.
    pub async fn readable(&mut self) -> Result<()> {
        let buf = self.r.fill_buf().await?;
        if buf.is_empty() {
            return Err(ImapError::Io(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "connection closed by the server",
            )));
        }
        Ok(())
    }

    /// Reads and handles one untagged response during IDLE.
    pub async fn idle_read(&mut self) -> Result<()> {
        let line = self.read_timeout(COMMAND_TIMEOUT).await?;
        let r = proto::parse(&line)?;
        self.note(&r)
    }

    /// Ends IDLE (DONE) and waits for its tagged answer.
    pub async fn idle_done(&mut self, tag: &str) -> Result<()> {
        self.write(b"DONE\r\n").await?;
        self.collect(tag, COMMAND_TIMEOUT).await.map(|_| ())
    }

    /// LOGOUT; errors are ignored (the connection is closed either way).
    pub async fn logout(&mut self) {
        let tag = self.tag();
        if self
            .write(format!("{tag} LOGOUT\r\n").as_bytes())
            .await
            .is_ok()
        {
            let _ = tokio::time::timeout(Duration::from_secs(5), async {
                while let Ok(line) = proto::read_response(&mut self.r).await {
                    if line.starts_with(tag.as_bytes()) {
                        break;
                    }
                }
            })
            .await;
        }
        let _ = self.r.get_mut().shutdown().await;
    }
}
