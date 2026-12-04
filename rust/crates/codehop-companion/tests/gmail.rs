//! Port of companion/test/gmail.test.js and the fetch-size scenarios of companion/bench: Gmail reads only header
//! fields and text parts. Checked against an in-process fake IMAP server (tests/common/fake_imap.rs): the message
//! handed on is the same as when the whole message was fetched and parsed; spam, sent/draft skipping, the
//! catch-up after start, the retries and the fetch sizes behave as in the Node.js companion.

mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use codehop_companion::imap::client::Client;
use codehop_companion::ingest::Message;
use codehop_companion::log::Log;
use codehop_companion::sources::gmail::{GmailOptions, start_gmail};
use codehop_companion::sources::gmail_body::{
    self, HTML_PART_CAP, MetaRow, PART_CAP, ROOT_HEADERS, ReadMail, WHOLE_BELOW, parse_mail,
    plan_body,
};
use codehop_companion::sources::{Source, SourceStatus};
use codehop_companion::util::now_ms;
use common::fake_imap::{FakeGmail, FetchLog};
use tokio::net::TcpStream;

// ------------------------------------------------------------------------------------------------- fixtures

fn crlf(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() + s.len() / 20);
    let mut prev = 0u8;
    for &b in s {
        if b == b'\n' && prev != b'\r' {
            out.push(b'\r');
        }
        out.push(b);
        prev = b;
    }
    out
}

fn b64(buf: &[u8]) -> Vec<u8> {
    let s = base64::engine::general_purpose::STANDARD.encode(buf);
    let mut out = Vec::new();
    for chunk in s.as_bytes().chunks(76) {
        out.extend_from_slice(chunk);
        out.extend_from_slice(b"\r\n");
    }
    out
}

/// Quoted-printable for short lines (no soft breaks needed); encodes '=', non-ASCII and controls.
fn qp(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b == b'\n' || ((0x20..0x7f).contains(&b) && b != b'=') {
                (b as char).to_string()
            } else {
                format!("={b:02X}")
            }
        })
        .collect()
}

/// Deterministic, incompressible-looking content.
fn pdf(n: usize) -> Vec<u8> {
    let mut x: u32 = 12345;
    (0..n)
        .map(|_| {
            x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (x >> 24) as u8
        })
        .collect()
}

const HEAD: &str = "Delivered-To: me@gmail.com
Received: by 2002:a05:6000:1:b0:1 with SMTP id x; Fri, 4 Dec 2026 07:00:00 -0800 (PST)
Authentication-Results: mx.google.com;
       dkim=pass header.i=@accounts.example.com header.s=s1 header.b=abc;
       spf=pass (google.com: domain of noreply@accounts.example.com designates 1.2.3.4 as permitted sender) smtp.mailfrom=noreply@accounts.example.com;
       dmarc=pass (p=REJECT sp=REJECT dis=NONE) header.from=example.com
Received: from mail.example.com (mail.example.com [1.2.3.4]) by mx.google.com
Authentication-Results: spoofed.example; dmarc=pass header.from=evil.example
DKIM-Signature: v=1; a=rsa-sha256; d=accounts.example.com; s=s1; b=abc
From: =?UTF-8?Q?Beispiel_Konto_=C3=9Cberpr=C3=BCfung?= <noreply@accounts.example.com>
To: me@gmail.com
Subject: =?UTF-8?B?RGVpbiBCZXN0w6R0aWd1bmdzY29kZQ==?=
Date: Fri, 04 Dec 2026 15:59:58 +0000
Message-ID: <abc@example.com>
MIME-Version: 1.0
";

const HTML: &str = "<html><body><p>Hallo,</p><p>dein Bestätigungscode lautet <b>482913</b>.</p><p>Gültig für 10 Minuten.</p><img src=\"cid:logo\"></body></html>";
const PLAIN: &str = "Hallo,\n\ndein Bestätigungscode lautet 482913.\nGültig für 10 Minuten.\n";

fn alternative(b: &str) -> String {
    format!(
        "Content-Type: multipart/alternative; boundary=\"{b}\"

--{b}
Content-Type: text/plain; charset=\"UTF-8\"
Content-Transfer-Encoding: quoted-printable

{}
--{b}
Content-Type: text/html; charset=\"UTF-8\"
Content-Transfer-Encoding: quoted-printable

{}
--{b}--
",
        qp(PLAIN),
        qp(HTML)
    )
}

fn cat(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

fn fixtures() -> Vec<(&'static str, Vec<u8>)> {
    let head = HEAD.as_bytes();
    vec![
        ("multipart/alternative, quoted-printable", crlf(&cat(&[head, alternative("alt-1").as_bytes()]))),
        (
            "multipart/mixed with a 5 MB attachment",
            cat(&[
                &crlf(
                    format!(
                        "{HEAD}Content-Type: multipart/mixed; boundary=\"mix-1\"\n\nThis is a multi-part message in MIME format.\n\n--mix-1\n{}\n--mix-1\nContent-Type: application/pdf; name=\"rechnung.pdf\"\nContent-Disposition: attachment; filename=\"rechnung.pdf\"\nContent-Transfer-Encoding: base64\n\n",
                        alternative("alt-2")
                    )
                    .as_bytes(),
                ),
                &b64(&pdf(5 * 1024 * 1024)),
                b"\r\n--mix-1--\r\n",
            ]),
        ),
        (
            "base64 text/plain, single part",
            cat(&[
                &crlf(format!("{HEAD}Content-Type: text/plain; charset=utf-8\nContent-Transfer-Encoding: base64\n\n").as_bytes()),
                &b64(PLAIN.as_bytes()),
            ]),
        ),
        (
            "ISO-8859-1 quoted-printable",
            crlf(format!("{HEAD}Content-Type: text/plain; charset=ISO-8859-1\nContent-Transfer-Encoding: quoted-printable\n\nIhr Best=E4tigungscode: 739104\nGr=FC=DFe\n").as_bytes()),
        ),
        (
            "windows-1252 base64 html in multipart/alternative",
            cat(&[
                &crlf(format!("{HEAD}Content-Type: multipart/alternative; boundary=\"alt-3\"\n\n--alt-3\nContent-Type: text/html; charset=windows-1252\nContent-Transfer-Encoding: base64\n\n").as_bytes()),
                &b64(b"<p>Ihr Best\xe4tigungscode \x96 <b>551203</b> \x80</p>"),
                b"\r\n--alt-3--\r\n",
            ]),
        ),
        (
            "Shift_JIS and KOI8-R parts",
            cat(&[
                &crlf(format!("{HEAD}Content-Type: multipart/mixed; boundary=\"mix-2\"\n\n--mix-2\nContent-Type: text/plain; charset=Shift_JIS\nContent-Transfer-Encoding: base64\n\n").as_bytes()),
                &b64(&[0x83, 0x52, 0x81, 0x5b, 0x83, 0x68, 0x3a, 0x20, 0x33, 0x31, 0x34, 0x31, 0x35, 0x39]),
                &crlf(b"\n--mix-2\nContent-Type: text/plain; charset=koi8-r\nContent-Transfer-Encoding: 8bit\n\n"),
                &[0xeb, 0xcf, 0xc4, 0x3a, 0x20, 0x32, 0x37, 0x31, 0x38, 0x32, 0x38],
                b"\r\n--mix-2--\r\n",
            ]),
        ),
        (
            "HTML only, single part",
            crlf(format!("{HEAD}Content-Type: text/html; charset=utf-8\nContent-Transfer-Encoding: quoted-printable\n\n{}\n", qp(HTML)).as_bytes()),
        ),
        (
            "HTML only inside multipart/mixed with an image",
            cat(&[
                &crlf(format!("{HEAD}Content-Type: multipart/mixed; boundary=\"mix-3\"\n\n--mix-3\nContent-Type: multipart/alternative; boundary=\"alt-4\"\n\n--alt-4\nContent-Type: text/html; charset=utf-8\n\n{HTML}\n--alt-4--\n\n--mix-3\nContent-Type: image/png\nContent-Transfer-Encoding: base64\n\n").as_bytes()),
                &b64(&pdf(4000)),
                b"\r\n--mix-3--\r\n",
            ]),
        ),
        (
            "multipart/related html with an inline image",
            cat(&[
                &crlf(format!("{HEAD}Content-Type: multipart/related; boundary=\"rel-1\"; type=\"text/html\"\n\n--rel-1\nContent-Type: text/html; charset=utf-8\n\n{HTML}\n--rel-1\nContent-Type: image/png\nContent-ID: <logo>\nContent-Disposition: inline; filename=\"logo.png\"\nContent-Transfer-Encoding: base64\n\n").as_bytes()),
                &b64(&pdf(20000)),
                b"\r\n--rel-1--\r\n",
            ]),
        ),
        (
            "text attachments next to the body",
            crlf(format!("{HEAD}Content-Type: multipart/mixed; boundary=\"mix-4\"\n\n--mix-4\nContent-Type: text/plain; charset=utf-8\n\nCode: 604311\n--mix-4\nContent-Type: text/plain; charset=utf-8\nContent-Disposition: attachment; filename=\"log.txt\"\n\nOrder 99887766 code 123123\n--mix-4\nContent-Type: text/plain; charset=utf-8; name=\"named.txt\"\n\nKundennummer 55443322\n--mix-4\nContent-Type: text/html; charset=utf-8\nContent-Disposition: inline\n\n<p>Footer 2026</p>\n--mix-4--\n").as_bytes()),
        ),
        (
            "format=flowed with delsp",
            cat(&[
                &crlf(format!("{HEAD}Content-Type: text/plain; charset=utf-8; format=flowed; delsp=yes\n\n").as_bytes()),
                "Dein Code für die Anmeldung ist  \r\n908172. Er gilt 10 Min \r\nuten.\r\n".as_bytes(),
            ]),
        ),
        (
            "inline embedded message (forwarded)",
            crlf(format!("{HEAD}Content-Type: multipart/mixed; boundary=\"mix-5\"\n\n--mix-5\nContent-Type: text/plain; charset=utf-8\n\nWeitergeleitet:\n--mix-5\nContent-Type: message/rfc822\nContent-Disposition: inline\n\nFrom: Shop <shop@example.org>\nSubject: Ihr Code\nDate: Thu, 03 Dec 2026 10:00:00 +0000\nContent-Type: multipart/alternative; boundary=\"inner-1\"\n\n--inner-1\nContent-Type: text/plain; charset=utf-8\n\nCode 445566\n--inner-1\nContent-Type: text/html; charset=utf-8\n\n<p>Code <b>445566</b></p>\n--inner-1--\n--mix-5\nContent-Type: message/rfc822\nContent-Disposition: inline\n\nFrom: Other <other@example.org>\nSubject: Single\nContent-Type: text/plain; charset=utf-8\n\nSingle part 112233\n--mix-5\nContent-Type: message/rfc822\nContent-Disposition: attachment; filename=\"old.eml\"\n\nFrom: Hidden <hidden@example.org>\nSubject: Hidden\n\nHidden 999999\n--mix-5--\n").as_bytes()),
        ),
        (
            "delivery status report",
            crlf(format!("{HEAD}Content-Type: multipart/report; report-type=delivery-status; boundary=\"rep-1\"\n\n--rep-1\nContent-Type: text/plain; charset=utf-8\n\nDelivery failed.\n--rep-1\nContent-Type: message/delivery-status\n\nReporting-MTA: dns; mx.example.com\nFinal-Recipient: rfc822; someone@example.com\nStatus: 5.1.1\n--rep-1--\n").as_bytes()),
        ),
        (
            "empty text/plain next to HTML",
            crlf(format!("{HEAD}Content-Type: multipart/alternative; boundary=\"alt-5\"\n\n--alt-5\nContent-Type: text/plain; charset=utf-8\nContent-Transfer-Encoding: quoted-printable\n\n=\n--alt-5\nContent-Type: text/html; charset=utf-8\nContent-Transfer-Encoding: quoted-printable\n\n{}\n--alt-5--\n", qp(HTML)).as_bytes()),
        ),
        (
            "attachment only",
            cat(&[
                &crlf(format!("{HEAD}Content-Type: multipart/mixed; boundary=\"mix-6\"\n\n--mix-6\nContent-Type: application/zip; name=\"a.zip\"\nContent-Transfer-Encoding: base64\n\n").as_bytes()),
                &b64(&pdf(3000)),
                b"\r\n--mix-6--\r\n",
            ]),
        ),
        (
            "unencoded UTF-8 subject, no MIME headers",
            crlf("From: Bank <alerts@bank.example>\nSubject: Ihr Bestätigungscode 220044\nAuthentication-Results: mx.google.com; dmarc=fail header.from=bank.example\n\nCode 220044\n".as_bytes()),
        ),
    ]
}

fn fixture(name: &str) -> Vec<u8> {
    fixtures().into_iter().find(|(n, _)| *n == name).unwrap().1
}

// ------------------------------------------------------------------------------------------------- helpers

async fn open_all(server: &FakeGmail) -> Client<TcpStream> {
    let tcp = TcpStream::connect(("127.0.0.1", server.port))
        .await
        .unwrap();
    let mut c = Client::connect(tcp).await.unwrap();
    c.login("me@gmail.com", "pw").await.unwrap();
    c.examine(b"[Gmail]/All Mail").await.unwrap();
    c
}

struct Fetched {
    mail: ReadMail,
    bytes: usize,
    fetches: Vec<FetchLog>,
}

/// Reads a message the way the Gmail source does: first FETCH, then read_mail(). part_by_part: skip the shortcut
/// for small messages, so every fixture goes through the header + text-part path.
async fn fetch_like_gmail(server: &FakeGmail, raw: &[u8], part_by_part: bool) -> Fetched {
    let uid = server.add_now("\\All", raw);
    let mut c = open_all(server).await;
    server.reset_counters();
    let rows = c
        .uid_fetch(
            &uid.to_string(),
            &gmail_body::meta_items(!part_by_part),
            Duration::from_secs(30),
        )
        .await
        .unwrap();
    let row = MetaRow::from_fetch(&rows[0]).unwrap();
    let whole_below = if part_by_part { 0 } else { WHOLE_BELOW };
    let mail = gmail_body::read_mail(&mut c, &row, whole_below)
        .await
        .unwrap();
    Fetched {
        mail,
        bytes: server.bytes_sent(),
        fetches: server.fetches(),
    }
}

// --------------------------------------------------------------------------------------------- body reading

#[tokio::test]
async fn body_same_message_as_the_whole_source_for_every_fixture() {
    let server = FakeGmail::start().await;
    for (name, raw) in fixtures() {
        let f = fetch_like_gmail(&server, &raw, true).await;
        assert_eq!(f.mail, parse_mail(&raw), "{name}");
    }
}

/// Port of "the fixtures cover what they claim": the whole-source parse finds the codes, decodes the charsets and
/// reads the embedded messages, so the comparison above checks something.
#[test]
fn body_the_fixtures_cover_what_they_claim() {
    let text = |name: &str| parse_mail(&fixture(name)).text.replace("\r\n", "\n");
    let iso = text("ISO-8859-1 quoted-printable");
    assert!(iso.contains("Bestätigungscode: 739104\nGrüße"), "{iso:?}");
    let cp = text("windows-1252 base64 html in multipart/alternative");
    assert!(cp.contains("Bestätigungscode – 551203 €"), "{cp:?}");
    let att = text("text attachments next to the body");
    // a text part with a name but no disposition still counts as body text, an attachment does not
    assert_eq!(att, "Code: 604311\nKundennummer 55443322\nFooter 2026");
    assert!(text("HTML only, single part").contains("482913"));
    // codehop-core's own HTML converter: one line per block and no image text (html-to-text gave
    // "Hallo,\n\ndein ...\n\nGültig für 10 Minuten.\n\n[cid:logo]"; documented in mail.rs)
    assert_eq!(
        text("HTML only inside multipart/mixed with an image"),
        "Hallo,\ndein Bestätigungscode lautet 482913.\nGültig für 10 Minuten."
    );
    assert!(text("empty text/plain next to HTML").contains("482913"));
    let auth = parse_mail(&fixture("multipart/alternative, quoted-printable")).auth_results;
    assert_eq!(auth.len(), 2);
    assert!(auth[0].starts_with("mx.google.com;"), "topmost first");
}

/// Shift_JIS needs mail-parser's encoding_rs tables (codehop-core's `full-encoding` feature, which the companion
/// turns on); KOI8-R is built in.
#[test]
fn body_a_shift_jis_part_is_decoded() {
    let cjk = parse_mail(&fixture("Shift_JIS and KOI8-R parts"))
        .text
        .replace("\r\n", "\n");
    let (sjis, koi) = (cjk.find("コード: 314159"), cjk.find("Код: 271828"));
    assert!(sjis.is_some() && koi.is_some() && sjis < koi, "{cjk:?}");
}

/// format=flowed with delsp=yes: the soft line breaks are joined and the space before each goes.
#[test]
fn body_format_flowed_with_delsp_is_joined() {
    let flowed = parse_mail(&fixture("format=flowed with delsp"))
        .text
        .replace("\r\n", "\n");
    assert!(
        flowed.contains("ist 908172. Er gilt 10 Minuten."),
        "{flowed:?}"
    );
}

/// Inline message/rfc822 parts are part of the text, with their From/Subject/Date lines; an attached one is not.
#[test]
fn body_inline_embedded_messages_are_read() {
    let fwd = parse_mail(&fixture("inline embedded message (forwarded)"))
        .text
        .replace("\r\n", "\n");
    let pos = |s: &str| {
        fwd.find(s)
            .unwrap_or_else(|| panic!("{s} missing in {fwd:?}"))
    };
    assert!(pos("Weitergeleitet:") < pos("Subject: Ihr Code"));
    assert!(pos("Date: Thu, 03 Dec 2026 10:00:00 GMT") < pos("Code 445566"));
    assert!(pos("Code 445566") < pos("Single part 112233"));
    assert!(!fwd.contains("Hidden 999999"), "{fwd:?}");
}

/// An inline text/html part that follows the text/plain part of a multipart/mixed message is added to the text.
#[test]
fn body_an_inline_html_part_next_to_the_text_is_read() {
    let att = parse_mail(&fixture("text attachments next to the body"))
        .text
        .replace("\r\n", "\n");
    assert!(att.ends_with("\nFooter 2026"), "{att:?}");
}

#[tokio::test]
async fn body_a_small_mail_comes_whole_with_the_first_fetch() {
    let server = FakeGmail::start().await;
    let raw = fixture("multipart/alternative, quoted-printable");
    assert!(raw.len() < WHOLE_BELOW);
    let f = fetch_like_gmail(&server, &raw, false).await;
    assert_eq!(f.fetches.len(), 1);
    assert_eq!(f.fetches[0].source_max(), Some(WHOLE_BELOW));
    assert_eq!(f.mail, parse_mail(&raw));
}

#[tokio::test]
async fn body_a_5_mb_attachment_is_never_fetched_nor_the_html_twin() {
    let server = FakeGmail::start().await;
    let raw = fixture("multipart/mixed with a 5 MB attachment");
    assert!(raw.len() > 5 * 1024 * 1024);
    let f = fetch_like_gmail(&server, &raw, false).await;
    assert!(
        f.bytes < WHOLE_BELOW + 4 * 1024,
        "fetched {} bytes",
        f.bytes
    );
    assert_eq!(f.fetches.len(), 2);
    assert_eq!(f.fetches[0].source_max(), Some(WHOLE_BELOW));
    assert_eq!(f.fetches[1].source_max(), None, "no whole-message fetch");
    assert!(
        f.fetches[1]
            .items
            .contains(&format!("HEADER.FIELDS ({})", ROOT_HEADERS.join(" ")))
    );
    assert_eq!(f.fetches[1].body_keys(), ["1.1", "1.1.MIME"]);
    assert_eq!(f.mail, parse_mail(&raw));
}

#[tokio::test]
async fn body_the_html_alternative_is_loaded_when_the_text_part_is_empty() {
    let server = FakeGmail::start().await;
    let f = fetch_like_gmail(&server, &fixture("empty text/plain next to HTML"), true).await;
    assert_eq!(f.fetches.len(), 3);
    assert_eq!(f.fetches[1].body_keys(), ["1", "1.MIME"]);
    assert_eq!(f.fetches[2].body_keys(), ["1", "1.MIME", "2", "2.MIME"]);
    assert!(f.mail.text.contains("482913"));
}

#[tokio::test]
async fn body_no_part_is_fetched_when_the_mail_has_no_text_part() {
    let server = FakeGmail::start().await;
    let f = fetch_like_gmail(&server, &fixture("attachment only"), true).await;
    assert_eq!(f.fetches.len(), 2, "the header fields still");
    assert_eq!(f.fetches[1].body_keys(), Vec::<String>::new());
    assert_eq!(f.mail.text, "");
    assert_eq!(f.mail.subject, "Dein Bestätigungscode");
}

#[tokio::test]
async fn body_each_text_part_is_capped_and_the_code_at_the_top_still_found() {
    let server = FakeGmail::start().await;
    let filler: String = (0..30000)
        .map(|i| format!("Zeile {i} mit etwas Text, Bestellung {}.", 100000 + i))
        .collect::<Vec<_>>()
        .join("\n");
    let raw = crlf(
        format!("{HEAD}Content-Type: multipart/mixed; boundary=\"big-1\"\n\n--big-1\nContent-Type: text/plain; charset=utf-8\n\nDein Bestätigungscode: 873421\n{filler}\n--big-1\nContent-Type: text/html; charset=utf-8\nContent-Disposition: inline\n\n<p>{filler}</p>\n--big-1--\n")
            .as_bytes(),
    );
    assert!(raw.len() > 2 * 1024 * 1024);
    let f = fetch_like_gmail(&server, &raw, false).await;
    assert!(
        f.bytes <= WHOLE_BELOW + PART_CAP + HTML_PART_CAP + 4096,
        "fetched {} bytes",
        f.bytes
    );
    // codehop-core keeps CRLF line ends in the text
    let text = f.mail.text.replace("\r\n", "\n");
    assert!(
        text.starts_with("Dein Bestätigungscode: 873421\nZeile 0 "),
        "{}",
        &text[..80]
    );
    let full = parse_mail(&raw).text.replace("\r\n", "\n");
    let head: Vec<&str> = text.lines().take(1000).collect();
    assert!(
        full.starts_with(&head.join("\n")),
        "the capped text is the start of the whole text"
    );
}

#[tokio::test]
async fn body_an_html_part_is_capped_lower_than_a_text_part() {
    const { assert!(HTML_PART_CAP < PART_CAP) };
    let server = FakeGmail::start().await;
    let filler =
        "<p>Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor.</p>\n"
            .repeat(36000);
    let single = crlf(format!("{HEAD}Content-Type: text/html; charset=utf-8\n\n<p>Dein Bestätigungscode: <b>482913</b>.</p>\n{filler}").as_bytes());
    assert!(single.len() > 3 * 1024 * 1024);
    let f = fetch_like_gmail(&server, &single, false).await;
    assert_eq!(
        f.fetches[1].partials(),
        [("TEXT".to_string(), HTML_PART_CAP)]
    );
    assert!(
        f.bytes <= WHOLE_BELOW + HTML_PART_CAP + 4096,
        "fetched {} bytes",
        f.bytes
    );
    let start = &f.mail.text[..f.mail.text.len().min(200)];
    assert!(
        start.starts_with("Dein Bestätigungscode: 482913"),
        "{start:?}"
    );
    let text = f.mail.text.replace("\r\n", "\n");
    let full = parse_mail(&single).text.replace("\r\n", "\n");
    let head: Vec<&str> = text.lines().take(500).collect();
    assert!(
        full.starts_with(&head.join("\n")),
        "the capped text is the start of the whole text"
    );
}

/// The benchmark's newsletter: HTML plus three inline images of 200 KB each. Only the HTML is fetched.
#[tokio::test]
async fn body_a_newsletter_with_inline_images_loads_only_its_html() {
    let server = FakeGmail::start().await;
    let rows: String = (0..220)
        .map(|i| format!("<tr><td style=\"padding:4px 8px;font-family:Arial,sans-serif;color:#333\">Zeile {i} mit Hinweisen zum Konto und zur Sicherheit.</td></tr>\n"))
        .collect();
    let html = format!(
        "<html><body><table><tr><td><p>Your verification code is <b>482913</b>.</p></td></tr>\n{rows}</table></body></html>"
    );
    let mut raw = crlf(format!("{HEAD}Content-Type: multipart/related; boundary=\"r1\"\n\n--r1\nContent-Type: text/html; charset=utf-8\n\n{html}\n").as_bytes());
    for i in 1..=3 {
        raw.extend(crlf(format!("--r1\nContent-Type: image/jpeg\nContent-ID: <img{i}>\nContent-Disposition: inline; filename=\"img{i}.jpg\"\nContent-Transfer-Encoding: base64\n\n").as_bytes()));
        raw.extend(b64(&pdf(200 * 1024 + i)));
        raw.extend_from_slice(b"\r\n");
    }
    raw.extend_from_slice(b"--r1--\r\n");
    assert!(raw.len() > 600 * 1024);
    let f = fetch_like_gmail(&server, &raw, false).await;
    assert_eq!(f.fetches.len(), 2);
    assert_eq!(f.fetches[1].body_keys(), ["1", "1.MIME"]);
    assert!(
        f.bytes < WHOLE_BELOW + html.len() + 8 * 1024,
        "fetched {} bytes",
        f.bytes
    );
    assert!(f.mail.text.contains("482913"));
    assert_eq!(f.mail, parse_mail(&raw));
}

#[tokio::test]
async fn body_works_when_the_server_answers_mime_sections_with_nothing() {
    let server = FakeGmail::start().await;
    server.inner.lock().unwrap().empty_mime = true;
    let raw = crlf(format!("{HEAD}Content-Type: multipart/mixed; boundary=\"m\"\n\n--m\nContent-Type: text/plain; charset=ISO-8859-1\nContent-Transfer-Encoding: quoted-printable\n\nIhr Best=E4tigungscode: 739104\nGr=FC=DFe\n--m--\n").as_bytes());
    let f = fetch_like_gmail(&server, &raw, true).await;
    assert!(
        f.mail
            .text
            .replace("\r\n", "\n")
            .contains("Bestätigungscode: 739104\nGrüße"),
        "{:?}",
        f.mail.text
    );
    assert_eq!(f.mail, parse_mail(&raw));
}

#[tokio::test]
async fn body_without_a_bodystructure_the_start_of_the_raw_message_is_read() {
    let server = FakeGmail::start().await;
    let raw = fixture("multipart/alternative, quoted-printable");
    let uid = server.add_now("\\All", &raw);
    let mut c = open_all(&server).await;
    let row = MetaRow {
        uid,
        ..MetaRow::default()
    };
    let mail = gmail_body::read_mail(&mut c, &row, WHOLE_BELOW)
        .await
        .unwrap();
    assert_eq!(mail, parse_mail(&raw));
    assert!(server.fetches().last().unwrap().source_max().unwrap() > 0);
    assert!(plan_body(None, true).is_none());
}

// ----------------------------------------------------------------------------------------- the Gmail source

fn code_mail(code: &str) -> Vec<u8> {
    crlf(format!("{HEAD}Content-Type: text/plain; charset=utf-8\n\nDein Code: {code}\n").as_bytes())
}

struct Run {
    gmail: codehop_companion::sources::gmail::Gmail,
    got: Arc<Mutex<Vec<Message>>>,
    log: Arc<Mutex<Vec<String>>>,
}

fn run(server: &FakeGmail, password: &str) -> Run {
    let got = Arc::new(Mutex::new(Vec::new()));
    let g = got.clone();
    let (log, lines) = Log::capture();
    let mut opts = GmailOptions::gmail(
        "me@gmail.com",
        password,
        Arc::new(move |m| g.lock().unwrap().push(m)),
        log,
    );
    opts.endpoint = server.endpoint();
    Run {
        gmail: start_gmail(opts),
        got,
        log: lines,
    }
}

async fn wait_for(check: impl Fn() -> bool, ms: u64) {
    let end = tokio::time::Instant::now() + Duration::from_millis(ms);
    while !check() {
        assert!(tokio::time::Instant::now() < end, "timed out");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

fn idle(s: &[SourceStatus]) -> bool {
    s.iter()
        .all(|x| x.state == codehop_companion::t!("state.idle"))
}

#[tokio::test]
async fn gmail_catch_up_reads_the_last_10_minutes_skips_sent_and_drafts() {
    let server = FakeGmail::start().await;
    let now = now_ms();
    server.add(
        "\\All",
        &code_mail("111111"),
        &["\\Inbox"],
        now - 20 * 60 * 1000,
    ); // too old
    server.add("\\All", &code_mail("222222"), &["\\Inbox"], now - 60 * 1000);
    server.add("\\All", &code_mail("333333"), &["\\Sent"], now - 30 * 1000);
    server.add("\\All", &code_mail("444444"), &["\\Draft"], now - 30 * 1000);
    server.add("\\Junk", &code_mail("555555"), &[], now - 5 * 1000);
    let r = run(&server, "abcd efgh ijkl mnop");
    wait_for(|| idle(&r.gmail.status()), 3000).await;
    wait_for(|| r.got.lock().unwrap().len() >= 2, 3000).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    let got = r.got.lock().unwrap().clone();
    assert_eq!(got.len(), 2);
    let inbox = got
        .iter()
        .find(|m| m.text.trim() == "Dein Code: 222222")
        .unwrap();
    assert_eq!(inbox.id.as_deref(), Some("7:2:\\All"));
    assert!(!inbox.spam);
    assert_eq!(inbox.source, "gmail");
    assert_eq!(inbox.from, "noreply@accounts.example.com");
    assert_eq!(inbox.from_name, "Beispiel Konto Überprüfung");
    assert_eq!(inbox.subject, "Dein Bestätigungscode");
    assert_eq!(inbox.received_at, Some((now - 60 * 1000) / 1000 * 1000));
    assert_eq!(inbox.auth_results.len(), 2);
    assert!(
        inbox.auth_results[0].starts_with("mx.google.com;")
            && inbox.auth_results[0].contains("dmarc=pass")
    );
    assert!(inbox.auth_results[1].starts_with("spoofed.example;"));
    let spam = got
        .iter()
        .find(|m| m.text.trim() == "Dein Code: 555555")
        .unwrap();
    assert!(spam.spam);
    assert_eq!(spam.id.as_deref(), Some("7:1:\\Junk"));
    // The password went in without its spaces
    assert_eq!(server.inner.lock().unwrap().logins, 2);
    r.gmail.stop();
}

#[tokio::test]
async fn gmail_new_mail_during_idle_is_read_once_sent_and_drafts_and_attachments_not_fetched() {
    let server = FakeGmail::start().await;
    server.add(
        "\\All",
        &code_mail("000001"),
        &["\\Inbox"],
        now_ms() - 3600 * 1000,
    );
    let r = run(&server, "pw");
    wait_for(|| idle(&r.gmail.status()), 3000).await;
    assert_eq!(r.got.lock().unwrap().len(), 0);
    server.reset_counters();
    server.deliver("\\All", &code_mail("777777"), &["\\Sent"]);
    server.deliver("\\All", &code_mail("888888"), &["\\Draft"]);
    server.deliver(
        "\\All",
        &fixture("multipart/mixed with a 5 MB attachment"),
        &["\\Inbox"],
    );
    wait_for(|| !r.got.lock().unwrap().is_empty(), 5000).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    {
        let got = r.got.lock().unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].id.as_deref(), Some("7:4:\\All"));
        assert!(got[0].text.contains("dein Bestätigungscode lautet 482913"));
    }
    assert!(
        server.bytes_sent() < WHOLE_BELOW + 16 * 1024,
        "fetched {} bytes",
        server.bytes_sent()
    );
    // Sent mail and drafts get no second fetch
    let body: Vec<String> = server
        .fetches()
        .into_iter()
        .filter(|f| f.has_body_parts())
        .map(|f| f.range)
        .collect();
    assert_eq!(body, ["4"]);

    // A nudge without new mail is handed on nothing and loads nothing ("n:*" would match the newest mail again)
    r.gmail.nudge();
    server.deliver("\\Junk", &code_mail("999999"), &[]);
    wait_for(|| r.got.lock().unwrap().len() >= 2, 3000).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    server.reset_counters();
    r.gmail.nudge();
    tokio::time::sleep(Duration::from_millis(150)).await;
    let got = r.got.lock().unwrap().clone();
    assert_eq!(got.len(), 2);
    assert!(got[1].spam);
    assert_eq!(got[1].id.as_deref(), Some("7:1:\\Junk"));
    let fetches = server.fetches();
    assert_eq!(fetches.len(), 2, "one per folder: {fetches:?}");
    for f in &fetches {
        let (lo, hi) = f.range.split_once(':').unwrap();
        assert!(lo.parse::<u32>().is_ok());
        assert_eq!(hi, "4294967295");
    }
    assert_eq!(server.bytes_sent(), 0);
    r.gmail.stop();
}

fn big_code_mail() -> Vec<u8> {
    let filler = format!("{}\n", "QUFB".repeat(19)).repeat(1500);
    crlf(format!("{HEAD}Content-Type: multipart/mixed; boundary=\"b\"\n\n--b\nContent-Type: text/plain; charset=utf-8\n\nDein Code: 482913\n--b\nContent-Type: application/octet-stream\nContent-Transfer-Encoding: base64\n\n{filler}--b--\n").as_bytes())
}

#[tokio::test]
async fn gmail_a_large_mail_whose_text_fetch_is_refused_is_read_again_the_next_one_too() {
    let server = FakeGmail::start().await;
    server.inner.lock().unwrap().refuse_body_fetches = 1;
    let r = run(&server, "pw");
    wait_for(|| idle(&r.gmail.status()), 3000).await;
    server.deliver("\\All", &big_code_mail(), &["\\Inbox"]);
    server.deliver("\\All", &code_mail("111222"), &["\\Inbox"]);
    wait_for(|| r.got.lock().unwrap().len() >= 2, 10_000).await;
    let texts: Vec<String> = r
        .got
        .lock()
        .unwrap()
        .iter()
        .map(|m| m.text.trim().to_string())
        .collect();
    assert_eq!(texts, ["Dein Code: 482913", "Dein Code: 111222"]);
    assert!(
        r.log
            .lock()
            .unwrap()
            .iter()
            .any(|l| l.contains("gmail/all") && l.starts_with("Warn"))
    );
    r.gmail.stop();
}

#[tokio::test]
async fn gmail_a_connection_cut_during_the_text_fetch_reconnects_and_reads_the_mail() {
    let server = FakeGmail::start().await;
    server.inner.lock().unwrap().drop_body_fetches = 1;
    let r = run(&server, "pw");
    wait_for(|| idle(&r.gmail.status()), 3000).await;
    server.deliver("\\All", &big_code_mail(), &["\\Inbox"]);
    wait_for(|| !r.got.lock().unwrap().is_empty(), 10_000).await;
    assert_eq!(r.got.lock().unwrap()[0].text.trim(), "Dein Code: 482913");
    assert!(server.inner.lock().unwrap().logins >= 3, "reconnected");
    r.gmail.stop();
}

#[tokio::test]
async fn gmail_a_wrong_app_password_is_reported_and_retried() {
    let server = FakeGmail::start().await;
    server.inner.lock().unwrap().password = Some("right".into());
    let r = run(&server, "wrong");
    wait_for(
        || {
            r.gmail.status().iter().all(|s| {
                s.error.as_deref() == Some(codehop_companion::t!("gmail.authFailed").as_str())
            })
        },
        3000,
    )
    .await;
    for s in r.gmail.status() {
        assert_eq!(s.state, codehop_companion::t!("state.disconnected"));
    }
    r.gmail.stop();
}

#[tokio::test]
async fn gmail_a_folder_not_shown_in_imap_is_reported_as_missing() {
    let server = FakeGmail::start().await;
    server.inner.lock().unwrap().folders[1].listed = false;
    let r = run(&server, "pw");
    wait_for(
        || r.gmail.status()[1].state == codehop_companion::t!("state.missing"),
        3000,
    )
    .await;
    let st = r.gmail.status();
    assert_eq!(st[1].folder, "gmail/spam");
    assert!(st[1].error.as_deref().unwrap().contains("\\Junk"));
    wait_for(|| idle(&r.gmail.status()[..1]), 3000).await;
    r.gmail.stop();
}
