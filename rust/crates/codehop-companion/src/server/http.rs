//! A small HTTP/1.1 server connection: request heads, bodies with limits, responses.
//!
//! Written for this API rather than taken from a framework so the edge cases behave as in the Node.js companion:
//! a request target that does not parse is answered by the router (404, or 401 for an upgrade) instead of a
//! generic 400, an oversized body is read on and thrown away up to 64 KB past its limit so the client still gets
//! the 413 answer, and a WebSocket upgrade can be refused with a bare status line.

use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};

/// Largest request head (request line and header fields), as Node's default `maxHeaderSize`.
pub const MAX_HEAD: usize = 16 * 1024;
/// How far past its limit a body is still read (and thrown away) so the client receives the 413 answer.
pub const DRAIN_EXTRA: usize = 64 * 1024;

/// A client connection with the bytes read but not yet used.
pub struct Conn<S> {
    pub stream: S,
    pub buf: Vec<u8>,
    pub peer: SocketAddr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Framing {
    Empty,
    Length(u64),
    Chunked,
}

/// The request line and header fields of one request.
#[derive(Debug)]
pub struct Head {
    pub method: String,
    pub target: String,
    pub minor: u8,
    /// Lower-case names, values as latin1 text; repeated fields joined like Node does.
    pub headers: Vec<(String, String)>,
    pub framing: Framing,
    pub keep_alive: bool,
}

impl Head {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    /// `Connection: upgrade` with `Upgrade: websocket`.
    pub fn is_upgrade(&self) -> bool {
        let conn_upgrade = self.header("connection").is_some_and(|v| {
            v.split(',')
                .any(|t| t.trim().eq_ignore_ascii_case("upgrade"))
        });
        conn_upgrade && self.header("upgrade").is_some()
    }
}

#[derive(Debug)]
pub enum HeadError {
    /// The client closed the connection (or went idle) before a request started.
    Closed,
    TooLarge,
    Bad,
    Io(io::Error),
}

/// Header fields Node keeps only the first of; others are joined with ", ".
const SINGLE: &[&str] = &[
    "age",
    "authorization",
    "content-length",
    "content-type",
    "etag",
    "expires",
    "from",
    "host",
    "if-modified-since",
    "if-unmodified-since",
    "last-modified",
    "location",
    "max-forwards",
    "proxy-authorization",
    "referer",
    "retry-after",
    "server",
    "user-agent",
];

fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| b as char).collect()
}

impl<S: AsyncRead + AsyncWrite + Unpin> Conn<S> {
    pub fn new(stream: S, peer: SocketAddr) -> Conn<S> {
        Conn {
            stream,
            buf: Vec::new(),
            peer,
        }
    }

    /// Reads more bytes into the buffer; Ok(0) at end of stream.
    pub async fn fill(&mut self) -> io::Result<usize> {
        let mut tmp = [0u8; 16 * 1024];
        let n = self.stream.read(&mut tmp).await?;
        self.buf.extend_from_slice(&tmp[..n]);
        Ok(n)
    }

    /// Reads the next request head. `idle` bounds the wait for its first byte, `total` the whole head.
    pub async fn read_head(&mut self, idle: Duration, total: Duration) -> Result<Head, HeadError> {
        let deadline = tokio::time::Instant::now() + total;
        if self.buf.is_empty() {
            match tokio::time::timeout(idle, self.fill()).await {
                Err(_) | Ok(Ok(0)) => return Err(HeadError::Closed),
                Ok(Err(e)) => return Err(HeadError::Io(e)),
                Ok(Ok(_)) => {}
            }
        }
        loop {
            // Blank lines before a request line are allowed (RFC 9112 2.2)
            while self.buf.starts_with(b"\r\n") || self.buf.starts_with(b"\n") {
                let n = if self.buf[0] == b'\r' { 2 } else { 1 };
                self.buf.drain(..n);
            }
            let mut headers = [httparse::EMPTY_HEADER; 128];
            let mut req = httparse::Request::new(&mut headers);
            match req.parse(&self.buf) {
                Ok(httparse::Status::Complete(len)) => {
                    let head = build_head(&req)?;
                    self.buf.drain(..len);
                    return Ok(head);
                }
                Ok(httparse::Status::Partial) => {
                    if self.buf.len() > MAX_HEAD {
                        return Err(HeadError::TooLarge);
                    }
                }
                Err(httparse::Error::TooManyHeaders) => return Err(HeadError::TooLarge),
                Err(_) => return Err(HeadError::Bad),
            }
            match tokio::time::timeout_at(deadline, self.fill()).await {
                Err(_) | Ok(Ok(0)) => return Err(HeadError::Closed),
                Ok(Err(e)) => return Err(HeadError::Io(e)),
                Ok(Ok(_)) => {}
            }
        }
    }

    async fn need(&mut self, n: usize) -> io::Result<()> {
        while self.buf.len() < n {
            if self.fill().await? == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "connection closed",
                ));
            }
        }
        Ok(())
    }

    async fn line(&mut self) -> io::Result<Vec<u8>> {
        loop {
            if let Some(i) = self.buf.iter().position(|&b| b == b'\n') {
                let mut line: Vec<u8> = self.buf.drain(..=i).collect();
                line.pop();
                if line.last() == Some(&b'\r') {
                    line.pop();
                }
                return Ok(line);
            }
            if self.buf.len() > MAX_HEAD {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "chunk line too long",
                ));
            }
            if self.fill().await? == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "connection closed",
                ));
            }
        }
    }

    pub async fn write_all(&mut self, data: &[u8]) -> io::Result<()> {
        self.stream.write_all(data).await?;
        self.stream.flush().await
    }
}

fn build_head(req: &httparse::Request<'_, '_>) -> Result<Head, HeadError> {
    let method = req.method.ok_or(HeadError::Bad)?.to_string();
    let target = req.path.ok_or(HeadError::Bad)?.to_string();
    let minor = req.version.ok_or(HeadError::Bad)?;
    let mut headers: Vec<(String, String)> = Vec::new();
    for h in req.headers.iter() {
        let name = h.name.to_ascii_lowercase();
        let value = latin1(h.value).trim().to_string();
        if let Some(existing) = headers.iter_mut().find(|(k, _)| *k == name) {
            if !SINGLE.contains(&name.as_str()) {
                existing.1.push_str(", ");
                existing.1.push_str(&value);
            }
        } else {
            headers.push((name, value));
        }
    }
    let get = |n: &str| {
        headers
            .iter()
            .find(|(k, _)| k == n)
            .map(|(_, v)| v.as_str())
    };
    let chunked = get("transfer-encoding").is_some_and(|v| {
        v.rsplit(',')
            .next()
            .is_some_and(|last| last.trim().eq_ignore_ascii_case("chunked"))
    });
    let framing = match (chunked, get("content-length")) {
        (true, Some(_)) => return Err(HeadError::Bad),
        (true, None) => Framing::Chunked,
        (false, Some(len)) => {
            if len.is_empty() || !len.bytes().all(|b| b.is_ascii_digit()) {
                return Err(HeadError::Bad);
            }
            match len.parse::<u64>() {
                Ok(0) => Framing::Empty,
                Ok(n) => Framing::Length(n),
                Err(_) => return Err(HeadError::Bad),
            }
        }
        (false, None) => {
            if get("transfer-encoding").is_some() {
                return Err(HeadError::Bad);
            }
            Framing::Empty
        }
    };
    let connection = get("connection").unwrap_or("").to_ascii_lowercase();
    let tokens: Vec<&str> = connection.split(',').map(str::trim).collect();
    let keep_alive = if minor >= 1 {
        !tokens.contains(&"close")
    } else {
        tokens.contains(&"keep-alive")
    };
    Ok(Head {
        method,
        target,
        minor,
        headers,
        framing,
        keep_alive,
    })
}

#[derive(Debug)]
pub enum BodyError {
    /// The body is over the limit. `reset`: it was even larger than the limit plus [`DRAIN_EXTRA`], and the
    /// connection must be closed without an answer.
    TooLarge {
        reset: bool,
    },
    Io(io::Error),
}

/// The body of one request, read on demand.
pub struct Body {
    framing: Framing,
    /// Length framing: bytes left. Chunked: bytes left in the current chunk.
    left: u64,
    done: bool,
}

impl Body {
    pub fn new(framing: Framing) -> Body {
        Body {
            framing,
            left: match framing {
                Framing::Length(n) => n,
                _ => 0,
            },
            done: framing == Framing::Empty,
        }
    }

    pub fn is_done(&self) -> bool {
        self.done
    }

    pub fn declared_len(&self) -> Option<u64> {
        match self.framing {
            Framing::Length(n) => Some(n),
            Framing::Empty => Some(0),
            Framing::Chunked => None,
        }
    }

    /// The next piece of the body, or None at its end.
    pub async fn next<S: AsyncRead + AsyncWrite + Unpin>(
        &mut self,
        conn: &mut Conn<S>,
    ) -> io::Result<Option<Vec<u8>>> {
        if self.done {
            return Ok(None);
        }
        match self.framing {
            Framing::Empty => {
                self.done = true;
                Ok(None)
            }
            Framing::Length(_) => {
                if self.left == 0 {
                    self.done = true;
                    return Ok(None);
                }
                if conn.buf.is_empty() {
                    conn.need(1).await?;
                }
                let n = (conn.buf.len() as u64).min(self.left) as usize;
                self.left -= n as u64;
                Ok(Some(conn.buf.drain(..n).collect()))
            }
            Framing::Chunked => {
                if self.left == 0 {
                    let line = conn.line().await?;
                    let text = latin1(&line);
                    let size_text = text.split(';').next().unwrap_or("").trim();
                    let size = u64::from_str_radix(size_text, 16).map_err(|_| {
                        io::Error::new(io::ErrorKind::InvalidData, "bad chunk size")
                    })?;
                    if size == 0 {
                        // Trailer fields up to the blank line
                        while !conn.line().await?.is_empty() {}
                        self.done = true;
                        return Ok(None);
                    }
                    self.left = size;
                }
                if conn.buf.is_empty() {
                    conn.need(1).await?;
                }
                let n = (conn.buf.len() as u64).min(self.left) as usize;
                self.left -= n as u64;
                let data: Vec<u8> = conn.buf.drain(..n).collect();
                if self.left == 0 {
                    conn.need(2).await?;
                    if conn.buf.starts_with(b"\r\n") {
                        conn.buf.drain(..2);
                    } else if conn.buf.starts_with(b"\n") {
                        conn.buf.drain(..1);
                    } else {
                        return Err(io::Error::new(io::ErrorKind::InvalidData, "bad chunk end"));
                    }
                }
                Ok(Some(data))
            }
        }
    }

    /// Reads the whole body up to `limit` bytes (see [`BodyError::TooLarge`]). A body over the limit is read on
    /// and thrown away up to `limit` + [`DRAIN_EXTRA`]; nothing of it is kept.
    pub async fn read_limited<S: AsyncRead + AsyncWrite + Unpin>(
        &mut self,
        conn: &mut Conn<S>,
        limit: usize,
    ) -> Result<Vec<u8>, BodyError> {
        let drain_limit = limit + DRAIN_EXTRA;
        let mut over = self.declared_len().is_some_and(|n| n > limit as u64);
        let mut size = 0usize;
        let mut out = Vec::new();
        while let Some(piece) = self.next(conn).await.map_err(BodyError::Io)? {
            size += piece.len();
            if size > limit {
                over = true;
            }
            if size > drain_limit {
                out.fill(0);
                return Err(BodyError::TooLarge { reset: true });
            }
            if !over {
                out.extend_from_slice(&piece);
            }
        }
        if over {
            out.fill(0);
            return Err(BodyError::TooLarge { reset: false });
        }
        Ok(out)
    }

    /// Reads and discards what is left of the body. False if more than `max` bytes were left (close the
    /// connection then) or the stream failed.
    pub async fn discard<S: AsyncRead + AsyncWrite + Unpin>(
        &mut self,
        conn: &mut Conn<S>,
        max: usize,
    ) -> bool {
        let mut size = 0usize;
        loop {
            match self.next(conn).await {
                Ok(Some(p)) => {
                    size += p.len();
                    if size > max {
                        return false;
                    }
                }
                Ok(None) => return true,
                Err(_) => return false,
            }
        }
    }
}

pub fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        413 => "Payload Too Large",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        _ => "Internal Server Error",
    }
}

/// A JSON response.
#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
    pub headers: Vec<(&'static str, String)>,
    pub close: bool,
}

impl Response {
    pub fn json(status: u16, body: &serde_json::Value) -> Response {
        Response {
            status,
            body: body.to_string().into_bytes(),
            headers: Vec::new(),
            close: false,
        }
    }

    pub fn bytes(&self, keep_alive: bool) -> Vec<u8> {
        let mut h = format!("HTTP/1.1 {} {}\r\n", self.status, reason(self.status));
        h.push_str("content-type: application/json; charset=utf-8\r\n");
        h.push_str("cache-control: no-store\r\n");
        for (k, v) in &self.headers {
            h.push_str(&format!("{k}: {v}\r\n"));
        }
        h.push_str(&format!(
            "date: {}\r\n",
            chrono::Utc::now().format("%a, %d %b %Y %H:%M:%S GMT")
        ));
        if keep_alive && !self.close {
            h.push_str("connection: keep-alive\r\nkeep-alive: timeout=5\r\n");
        } else {
            h.push_str("connection: close\r\n");
        }
        h.push_str(&format!("content-length: {}\r\n\r\n", self.body.len()));
        let mut out = h.into_bytes();
        out.extend_from_slice(&self.body);
        out
    }
}

/// A stream that first yields `prefix` (bytes already read past a request head), then reads from `inner`.
pub struct Prefixed<S> {
    prefix: Vec<u8>,
    pos: usize,
    inner: S,
}

impl<S> Prefixed<S> {
    pub fn new(prefix: Vec<u8>, inner: S) -> Prefixed<S> {
        Prefixed {
            prefix,
            pos: 0,
            inner,
        }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Prefixed<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if self.pos < self.prefix.len() {
            let n = (self.prefix.len() - self.pos).min(buf.remaining());
            let start = self.pos;
            buf.put_slice(&self.prefix[start..start + n]);
            self.pos += n;
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Prefixed<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}
