//! Pairing link for the Android app: `codeautofill://pair?url=<companion URL>&token=<phone token>`.
//!
//! The app only pairs with a companion on the user's own PC and rejects everything else:
//!   - http or https, no userinfo, no query, no fragment, port 1..65535
//!   - host is localhost, 127/8, 10/8, 172.16/12, 192.168/16, 100.64/10 (Tailscale),
//!     or a subdomain of ts.net (Tailscale MagicDNS) or local (mDNS)
//!   - no IPv6 literals, no shortened, octal or integer IPv4 forms, no public names or addresses
//!
//! Port of `companion/src/pairing.js` and `Pairing.kt`, one rule for both sides now. Where they differed, the
//! companion's stricter check is kept: an empty port ("host:") and port 0 are refused (`java.net.URI` accepted
//! them), host labels are ASCII `[a-z0-9-]` and do not start or end with '-' (the app accepted any Unicode letter
//! or digit and leading hyphens). [`check`] keeps the app's result shape (reason and display text).
//! `companion/test/fixtures/pairing-hosts.json` holds the shared cases.

use serde::{Deserialize, Serialize};

use crate::js;

/// Shortest phone token the app accepts.
pub const MIN_TOKEN_LENGTH: usize = 16;

/// Whitespace or an ISO control character (U+0000..U+001F, U+007F..U+009F).
fn has_space_or_control(s: &str) -> bool {
    s.chars()
        .any(|c| (c as u32) <= 0x1f || (0x7f..=0x9f).contains(&(c as u32)) || js::is_space_char(c))
}

/// Strict dotted quad: four decimal octets, no leading zeros.
pub fn ipv4(host: &str) -> Option<[u8; 4]> {
    let parts: Vec<&str> = host.split('.').collect();
    if parts.len() != 4 {
        return None;
    }
    let mut out = [0u8; 4];
    for (i, p) in parts.iter().enumerate() {
        if p.is_empty()
            || p.len() > 3
            || !p.bytes().all(|b| b.is_ascii_digit())
            || (p.len() > 1 && p.starts_with('0'))
        {
            return None;
        }
        out[i] = p.parse::<u16>().ok().filter(|&v| v <= 255)? as u8;
    }
    Some(out)
}

fn private_ipv4([a, b, ..]: [u8; 4]) -> bool {
    a == 127 // 127.0.0.0/8 loopback
        || a == 10 // 10.0.0.0/8
        || (a == 172 && (16..=31).contains(&b)) // 172.16.0.0/12
        || (a == 192 && b == 168) // 192.168.0.0/16
        || (a == 100 && (64..=127).contains(&b)) // 100.64.0.0/10 (Tailscale CGNAT)
}

fn is_subdomain_of(host: &str, suffix: &str) -> bool {
    host.ends_with(&format!(".{suffix}")) && host.len() > suffix.len() + 1
}

/// `^[a-z0-9]([a-z0-9-]*[a-z0-9])?$`
fn valid_label(l: &str) -> bool {
    let b = l.as_bytes();
    let edge = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    !b.is_empty() && edge(b[0]) && edge(b[b.len() - 1]) && b.iter().all(|&c| edge(c) || c == b'-')
}

/// True if the phone app accepts this host: loopback, private LAN, Tailscale or mDNS. Takes a host as it appears
/// in a URL (case and one trailing dot on names are ignored).
pub fn is_pairing_host(raw_host: &str) -> bool {
    if raw_host.is_empty() {
        return false;
    }
    let mut host = raw_host.to_lowercase();
    let trailing_dot = host.ends_with('.');
    if trailing_dot {
        host.pop();
    }
    if host.is_empty() {
        return false;
    }
    if host == "localhost" {
        return true;
    }
    // The phone's URI parser does not take "192.168.1.2." as an address, so neither do we.
    if let Some(ip) = ipv4(&host) {
        return !trailing_dot && private_ipv4(ip);
    }
    if !host.split('.').all(valid_label) {
        return false;
    }
    is_subdomain_of(&host, "ts.net") || is_subdomain_of(&host, "local")
}

/// An http(s) URL in the shape the phone accepts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingUrl {
    /// "http" or "https".
    pub scheme: String,
    /// As written (not lower-cased).
    pub host: String,
    pub port: Option<u16>,
    /// "" or a path starting with '/'.
    pub path: String,
}

/// Splits an http(s) URL into its parts, or returns `None` if the phone would not accept its shape.
pub fn parse_pairing_url(url: &str) -> Option<PairingUrl> {
    let s = js::trim(url);
    if s.is_empty() || has_space_or_control(s) || s.contains('\\') {
        return None;
    }
    // ^(https?):\/\/([^/?#]*)(\/[^?#]*)?$ (case-insensitive): no query, no fragment
    let sep = s.find("://")?;
    let scheme = s[..sep].to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let rest = &s[sep + 3..];
    let auth_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, path) = rest.split_at(auth_end);
    if !path.is_empty() && (!path.starts_with('/') || path.contains(['?', '#'])) {
        return None;
    }
    // "http://192.168.1.2@evil.com" really points to evil.com: never accept userinfo at all.
    if authority.contains('@') {
        return None;
    }
    if !path.is_empty()
        && !path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~%/".contains(&b))
    {
        return None;
    }
    // ^([^:[\]]+)(?::(\d{1,5}))?$ : a bracket (IPv6 literal) or a second colon fails here on purpose.
    let (host, port) = match authority.split_once(':') {
        Some((h, p)) => {
            if p.is_empty() || p.len() > 5 || !p.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            (h, Some(p.parse::<u32>().ok()?))
        }
        None => (authority, None),
    };
    if host.is_empty() || host.contains(['[', ']', ':']) {
        return None;
    }
    let port = match port {
        Some(p) if !(1..=65535).contains(&p) => return None,
        Some(p) => Some(p as u16),
        None => None,
    };
    Some(PairingUrl {
        scheme,
        host: host.to_string(),
        port,
        path: path.to_string(),
    })
}

/// True only for http(s) URLs without userinfo whose host the phone app accepts.
pub fn is_pairing_url(url: &str) -> bool {
    parse_pairing_url(url).is_some_and(|u| is_pairing_host(&u.host))
}

/// At least 16 characters (UTF-16 code units, as JavaScript counts), no whitespace or control characters.
pub fn token_ok(token: &str) -> bool {
    let s = js::trim(token);
    js::len_utf16(s) >= MIN_TOKEN_LENGTH && !has_space_or_control(s)
}

/// `encodeURIComponent`, plus `!'()*`: the link is passed through a quoted adb shell command.
fn encode_param(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    for b in v.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The companion URL and the pairing link for one address.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingLink {
    pub url: String,
    pub link: String,
}

/// Why [`pairing_link`] refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LinkError {
    /// Not a LAN, Tailscale or loopback address (or the port is out of range).
    Address,
    /// The phone token is too short or contains whitespace.
    Token,
}

impl std::fmt::Display for LinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            LinkError::Address => "not a LAN, Tailscale or loopback address",
            LinkError::Token => "phone token is too short or contains whitespace",
        })
    }
}

impl std::error::Error for LinkError {}

/// Builds the companion URL and the `codeautofill://` pairing link for one address, or says why the phone app
/// would reject the address, the port or the token.
pub fn pairing_link(host: &str, port: i64, token: &str) -> Result<PairingLink, LinkError> {
    let url = format!("http://{host}:{port}");
    if !is_pairing_url(&url) {
        return Err(LinkError::Address);
    }
    if !token_ok(token) {
        return Err(LinkError::Token);
    }
    let link = format!(
        "codeautofill://pair?url={}&token={}",
        encode_param(&url),
        encode_param(js::trim(token))
    );
    Ok(PairingLink { url, link })
}

/// Why the app refuses a pairing link.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reason {
    BadUrl,
    HostNotAllowed,
    BadToken,
}

/// The app's check of a scanned or opened pairing link.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Check {
    /// `url` without trailing slashes, `token` trimmed, `display` is host[:port] for the confirmation dialog.
    Ok {
        url: String,
        token: String,
        display: String,
    },
    /// `display` is host[:port] when the URL could be parsed, for the explanatory dialog.
    Rejected {
        reason: Reason,
        display: Option<String>,
    },
}

/// Validates the data of a pairing link (`url` and `token` parameters).
pub fn check(url: &str, token: &str) -> Check {
    let Some(u) = parse_pairing_url(url) else {
        return Check::Rejected {
            reason: Reason::BadUrl,
            display: None,
        };
    };
    let host = u.host.to_lowercase();
    let host = host.strip_suffix('.').unwrap_or(&host);
    if host.is_empty() {
        return Check::Rejected {
            reason: Reason::BadUrl,
            display: None,
        };
    }
    let display = match u.port {
        Some(p) => format!("{host}:{p}"),
        None => host.to_string(),
    };
    if !is_pairing_host(&u.host) {
        return Check::Rejected {
            reason: Reason::HostNotAllowed,
            display: Some(display),
        };
    }
    if !token_ok(token) {
        return Check::Rejected {
            reason: Reason::BadToken,
            display: Some(display),
        };
    }
    Check::Ok {
        url: js::trim(url).trim_end_matches('/').to_string(),
        token: js::trim(token).to_string(),
        display,
    }
}

/// A network interface address of the PC (`os.networkInterfaces()` entry).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Interface {
    /// Adapter name ("WLAN", "vEthernet (WSL)", ...).
    pub name: String,
    pub address: String,
    pub ipv4: bool,
    pub internal: bool,
}

/// An address the phone can reach.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candidate {
    pub name: String,
    pub ip: String,
}

fn virtual_adapter(name: &str) -> bool {
    let n = name.to_lowercase();
    ["vethernet", "virtualbox", "vmware", "wsl", "hyper-v"]
        .iter()
        .any(|v| n.contains(v))
}

/// Home network first, then Tailscale, then other private ranges.
fn rank(ip: &str) -> u8 {
    if ip.starts_with("192.168.") {
        return 0;
    }
    match ipv4(ip) {
        Some([100, b, ..]) if (64..=127).contains(&b) => 1,
        _ => 2,
    }
}

/// IPv4 addresses of this PC that the phone can reach and the app accepts, best first. Loopback is left out (the
/// phone's 127.0.0.1 is the phone), and so are public, link-local and virtual-adapter addresses.
pub fn candidate_addresses(interfaces: &[Interface]) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = interfaces
        .iter()
        .filter(|i| !virtual_adapter(&i.name))
        .filter(|i| {
            i.ipv4 && !i.internal && is_pairing_host(&i.address) && !i.address.starts_with("127.")
        })
        .map(|i| Candidate {
            name: i.name.clone(),
            ip: i.address.clone(),
        })
        .collect();
    out.sort_by_key(|c| rank(&c.ip)); // stable: same rank keeps the interface order
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "abcdefghijklmnop0123";

    #[derive(Deserialize)]
    struct Case {
        url: String,
        note: String,
    }
    #[derive(Deserialize)]
    struct Fixture {
        allow: Vec<Case>,
        deny: Vec<Case>,
    }

    fn fixture() -> Fixture {
        serde_json::from_str(include_str!(
            "../../../../companion/test/fixtures/pairing-hosts.json"
        ))
        .unwrap()
    }

    #[test]
    fn fixture_allow_and_deny() {
        let f = fixture();
        assert!(f.allow.len() >= 10);
        assert!(f.deny.len() >= 30);
        for c in &f.allow {
            assert!(is_pairing_url(&c.url), "{} ({})", c.url, c.note);
            assert!(
                matches!(check(&c.url, TOKEN), Check::Ok { .. }),
                "{} ({})",
                c.url,
                c.note
            );
        }
        for c in &f.deny {
            assert!(!is_pairing_url(&c.url), "{:?} ({})", c.url, c.note);
            assert!(
                matches!(check(&c.url, TOKEN), Check::Rejected { .. }),
                "{:?} ({})",
                c.url,
                c.note
            );
        }
    }

    #[test]
    fn ipv4_parser_is_strict() {
        assert_eq!(ipv4("192.168.0.1"), Some([192, 168, 0, 1]));
        for bad in [
            "192.168.0.01",
            "192.168.0.-1",
            "1.2.3.4.5",
            "1.2.3",
            "256.1.1.1",
            "1..2.3",
            "+1.2.3.4",
        ] {
            assert_eq!(ipv4(bad), None, "{bad}");
        }
    }

    #[test]
    fn pairing_host_takes_bare_hosts() {
        for h in [
            "localhost",
            "127.0.0.1",
            "10.0.0.1",
            "172.16.0.1",
            "192.168.1.2",
            "100.64.0.1",
            "pc.tail1.ts.net",
            "pc.local",
            "PC.Local.",
        ] {
            assert!(is_pairing_host(h), "{h}");
        }
        for h in [
            "",
            ".",
            "8.8.8.8",
            "169.254.1.1",
            "0.0.0.0",
            "192.168.1.2.",
            "ts.net",
            "local",
            "-pc.local",
            "pc..local",
            "[::1]",
            "evil.com",
            "pc-.local",
            "pç.local",
        ] {
            assert!(!is_pairing_host(h), "{h}");
        }
    }

    #[test]
    fn token_rules() {
        assert!(token_ok(TOKEN));
        assert!(token_ok(&"x".repeat(16)));
        assert!(token_ok(&format!("  {}  ", "x".repeat(16))));
        assert!(!token_ok("short-token-123"));
        assert!(!token_ok("abcdefgh ijklmnopq"));
        assert!(!token_ok("abcdefgh\u{7}ijklmnopq"));
        assert!(!token_ok("abcdefgh\u{85}ijklmnopq"));
        assert!(!token_ok(""));
    }

    fn decode(s: &str) -> String {
        let b = s.as_bytes();
        let mut out = Vec::new();
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'%' {
                out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap());
                i += 3;
            } else {
                out.push(b[i]);
                i += 1;
            }
        }
        String::from_utf8(out).unwrap()
    }

    fn query(link: &str, key: &str) -> String {
        let q = link.split_once('?').unwrap().1;
        q.split('&')
            .find_map(|kv| kv.strip_prefix(&format!("{key}=")))
            .map(decode)
            .unwrap()
    }

    #[test]
    fn pairing_link_builds_a_link_the_app_accepts() {
        let l = pairing_link("192.168.178.20", 47823, TOKEN).unwrap();
        assert_eq!(l.url, "http://192.168.178.20:47823");
        assert_eq!(
            l.link,
            format!("codeautofill://pair?url=http%3A%2F%2F192.168.178.20%3A47823&token={TOKEN}")
        );
        assert_eq!(query(&l.link, "url"), l.url);
        assert_eq!(query(&l.link, "token"), TOKEN);
        assert!(matches!(
            check(&query(&l.link, "url"), &query(&l.link, "token")),
            Check::Ok { .. }
        ));
    }

    #[test]
    fn pairing_link_encodes_every_shell_sensitive_character() {
        let token = "abc'def(ghi)jkl*mno!pq&r=s";
        let l = pairing_link("100.101.102.103", 47823, token).unwrap();
        assert!(!l.link.contains(['\'', '(', ')', '*', '!']));
        assert_eq!(query(&l.link, "token"), token);
    }

    #[test]
    fn pairing_link_refuses_what_the_app_would_reject() {
        for host in [
            "8.8.8.8",
            "0.0.0.0",
            "169.254.1.1",
            "evil.com",
            "127.1",
            "192.168.1.2@evil.com",
            "[::1]",
            "",
        ] {
            assert_eq!(
                pairing_link(host, 47823, TOKEN),
                Err(LinkError::Address),
                "{host}"
            );
        }
        for port in [0, 65536, -1] {
            assert_eq!(
                pairing_link("192.168.1.2", port, TOKEN),
                Err(LinkError::Address),
                "{port}"
            );
        }
        for token in ["", "short", "has space in the token"] {
            assert_eq!(
                pairing_link("192.168.1.2", 47823, token),
                Err(LinkError::Token),
                "{token}"
            );
        }
    }

    #[test]
    fn app_check_results() {
        assert_eq!(
            check("http://192.168.178.20:47823/", TOKEN),
            Check::Ok {
                url: "http://192.168.178.20:47823".into(),
                token: TOKEN.into(),
                display: "192.168.178.20:47823".into()
            }
        );
        assert_eq!(
            check("http://192.168.178.20:47823", "short-token-123"),
            Check::Rejected {
                reason: Reason::BadToken,
                display: Some("192.168.178.20:47823".into())
            }
        );
        assert!(matches!(
            check("http://192.168.178.20:47823", &"x".repeat(16)),
            Check::Ok { .. }
        ));
        assert_eq!(
            check("https://evil.com:8443", TOKEN),
            Check::Rejected {
                reason: Reason::HostNotAllowed,
                display: Some("evil.com:8443".into())
            }
        );
        assert_eq!(
            check("http://192.168.1.2@evil.com", TOKEN),
            Check::Rejected {
                reason: Reason::BadUrl,
                display: None
            }
        );
        assert!(matches!(
            check("http://192.168.1.2:47823/?x=1", TOKEN),
            Check::Rejected { .. }
        ));
        assert!(matches!(
            check("http://192.168.1.2:47823/#x", TOKEN),
            Check::Rejected { .. }
        ));
        assert_eq!(
            check("ftp://192.168.1.2", TOKEN),
            Check::Rejected {
                reason: Reason::BadUrl,
                display: None
            }
        );
        assert_eq!(
            check("http://my-pc.local.:47823", TOKEN),
            Check::Ok {
                url: "http://my-pc.local.:47823".into(),
                token: TOKEN.into(),
                display: "my-pc.local:47823".into()
            }
        );
        // Stricter than java.net.URI: an empty port and port 0
        assert!(!is_pairing_url("http://192.168.1.2:"));
        assert!(!is_pairing_url("http://192.168.1.2:0"));
    }

    #[test]
    fn candidate_addresses_keep_only_lan_and_tailscale_home_first() {
        let nic = |name: &str, address: &str, ipv4: bool, internal: bool| Interface {
            name: name.into(),
            address: address.into(),
            ipv4,
            internal,
        };
        let interfaces = [
            nic("Loopback Pseudo-Interface 1", "127.0.0.1", true, true),
            nic("Loopback Pseudo-Interface 1", "::1", false, true),
            nic("Tailscale", "100.101.102.103", true, false),
            nic("Tailscale", "fd7a:115c:a1e0::1", false, false),
            nic("Ethernet", "10.0.0.7", true, false),
            nic("WLAN", "192.168.178.20", true, false),
            nic("WLAN", "fe80::1", false, false),
            nic("Public uplink", "203.0.113.5", true, false),
            nic("APIPA adapter", "169.254.12.34", true, false),
            nic("vEthernet (WSL)", "172.20.0.1", true, false),
            nic("VMware Network Adapter VMnet8", "192.168.56.1", true, false),
            nic("Node 18 style", "172.16.4.4", true, false),
        ];
        let got = candidate_addresses(&interfaces);
        let want = [
            ("WLAN", "192.168.178.20"),
            ("Tailscale", "100.101.102.103"),
            ("Ethernet", "10.0.0.7"),
            ("Node 18 style", "172.16.4.4"),
        ];
        assert_eq!(
            got.iter()
                .map(|c| (c.name.as_str(), c.ip.as_str()))
                .collect::<Vec<_>>(),
            want
        );
        for c in &got {
            assert!(is_pairing_url(
                &pairing_link(&c.ip, 47823, TOKEN).unwrap().url
            ));
        }
        assert!(candidate_addresses(&[]).is_empty());
    }
}
