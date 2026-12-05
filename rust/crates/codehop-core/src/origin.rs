//! Origin binding: the registrable domain of hosts and mail domains, which page a code belongs to, whether it may
//! be filled in and submitted on its own, and when it is shown masked.
//!
//! Ports `extension/lib/origin.js` and the `registrable()` of `companion/src/services.js`. One implementation now
//! serves all three: the companion used the full Public Suffix List (tldts), while the extension (`origin.js`) and
//! the Android app (`Domains` in `Services.kt`) used a hand-picked excerpt of two-level suffixes. The full list is
//! kept (the companion's behaviour, and the safer one: an excerpt treats every unlisted private suffix as a
//! registrable domain, so two users of the same hosting service would share one "site").

use serde::{Deserialize, Serialize};

use crate::js;
use crate::psl;
use crate::store::Code;

/// Only fresh codes are filled in without a click.
pub const AUTO_MAX_AGE_MS: i64 = 5 * 60 * 1000;

/// Banks and payment services: their codes often confirm transfers, so they are never used without a click.
pub use crate::services::FINANCE;

/// Lower case, trimmed, without leading or trailing dots.
pub fn normalize_host(value: &str) -> String {
    js::trim(&value.to_lowercase())
        .trim_matches('.')
        .to_string()
}

/// Registrable domain (eTLD+1) of a host, a domain or a mail address, by the Public Suffix List with its private
/// section (as tldts with `allowPrivateDomains`, which the companion used).
///
/// Accepts host names, `user@host`, `host:port` and http(s) URLs. Returns `None` for IP addresses, `localhost` and
/// other single-label names, bare public suffixes and invalid host names. Unlike tldts, percent-encoded hosts,
/// hosts with tabs or newlines inside, non-http URL forms and full-width digits that browsers map to an IP
/// address are not decoded but rejected or taken as written; none of them is a sender or page domain.
pub fn registrable(host_or_domain: &str) -> Option<String> {
    if host_or_domain.is_empty() {
        return None;
    }
    // companion/src/services.js: lower case, leading and trailing dots removed, then tldts
    let lowered = host_or_domain.to_lowercase();
    let h = lowered.trim_matches('.');
    let host = if psl::is_valid_hostname(h) {
        h.to_string()
    } else {
        extract_hostname(h)?
    };
    if ip_like(&host) || !psl::is_valid_hostname(&host) {
        return None;
    }
    psl::domain(&host).map(str::to_string)
}

/// Host part of a URL-like input, as tldts' `extractHostname` finds it for the inputs Codehop passes
/// (authority with optional user info and port, optionally after `scheme://`).
fn extract_hostname(input: &str) -> Option<String> {
    // Tabs and line breaks are removed wherever they are, as browsers (and tldts) do before parsing
    let cleaned: String = input
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .collect();
    let s = cleaned.trim_matches(|c: char| c <= ' ');
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("data:") || lower.starts_with("javascript:") {
        return None;
    }
    let is_scheme = |p: &str| {
        p.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && p.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    };
    let mut special = true;
    let mut rest = s;
    // After "scheme://" or "//": what follows is an authority, whatever its port looks like
    let mut has_scheme = false;
    if rest.starts_with("//")
        || rest.starts_with("\\\\")
        || rest.starts_with("/\\")
        || rest.starts_with("\\/")
    {
        rest = rest.trim_start_matches(['/', '\\']);
        has_scheme = true;
    } else if let Some(pos) = rest.find(":/") {
        let scheme = &rest[..pos];
        if is_scheme(scheme) {
            has_scheme = true;
            let after = &rest[pos + 1..];
            match scheme.to_ascii_lowercase().as_str() {
                "http" | "https" | "ws" | "wss" | "ftp" => {
                    rest = after.trim_start_matches(['/', '\\'])
                }
                "file" => {
                    rest = after
                        .strip_prefix("//")
                        .or_else(|| after.strip_prefix("\\\\"))?;
                }
                _ => {
                    special = false;
                    rest = after.strip_prefix("//")?;
                }
            }
        }
    }
    let end = rest
        .find(|c: char| matches!(c, '/' | '?' | '#') || (special && c == '\\'))
        .unwrap_or(rest.len());
    let mut authority = &rest[..end];
    // Without "scheme://", the first ':' tells what the input is (tldts' cold path). An '@' after it makes it part
    // of user info ("user:pass@host").
    if !has_scheme
        && let Some((prefix, after)) = authority.split_once(':')
        && !after.contains('@')
    {
        let port_digits = !after.is_empty() && after.bytes().all(|b| b.is_ascii_digit());
        if matches!(
            prefix.to_ascii_lowercase().as_str(),
            "http" | "https" | "ws" | "wss" | "ftp"
        ) && !port_digits
        {
            authority = after; // a special scheme without slashes: "http:example.com"
        } else if !port_digits && !after.contains(':') && (!after.is_empty() || is_scheme(prefix)) {
            // "mailto:x" or "foo:bar" is a scheme with an opaque path, not host:port
            return None;
        }
    }
    if let Some(at) = authority.rfind('@') {
        authority = &authority[at + 1..];
    }
    if authority.starts_with('[') {
        return None; // IPv6 literal: never a domain
    }
    let host = match authority.matches(':').count() {
        0 => authority,
        1 => authority.split_once(':').map_or(authority, |(h, _)| h), // host:port, whatever the port
        _ => return None,                                             // a bare IPv6 address
    };
    if host.contains('%') {
        return None;
    }
    let host = host.trim_end_matches('.');
    if host.is_empty() {
        None
    } else {
        Some(host.to_lowercase())
    }
}

/// tldts' `isIp`, as far as its answer matters for a domain: an IPv4 address in any WHATWG form, an IPv6 address
/// or a host that ends in a number without being an address (not a valid host). All have no registrable domain.
fn ip_like(host: &str) -> bool {
    if host.contains(':') || host.contains(']') {
        return true;
    }
    let last = host.rsplit('.').next().unwrap_or(host);
    (!last.is_empty() && last.bytes().all(|b| b.is_ascii_digit()))
        || last
            .strip_prefix("0x")
            .is_some_and(|hex| hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Host name of a page URL ("https://a.b/x" -> "a.b"); a bare host name is passed through. Lower case, without
/// trailing dots, IPv6 addresses in brackets (as `new URL().hostname` gives them); "" when there is none.
pub fn host_of(page_url: &str) -> String {
    let s = js::trim(page_url);
    if s.is_empty() {
        return String::new();
    }
    if s.contains("://") {
        return url_hostname(s)
            .map(|h| normalize_host(&h))
            .unwrap_or_default();
    }
    normalize_host(s)
}

/// `new URL(s).hostname` for the URLs a browser tab can have, or `None` where the URL constructor throws. Hosts are
/// not converted to Punycode and IPv4 addresses are not canonicalised (pages report both already converted).
fn url_hostname(s: &str) -> Option<String> {
    let colon = s.find(':')?;
    let scheme = &s[..colon];
    if !scheme
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic())
        || !scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    {
        return None;
    }
    let scheme = scheme.to_ascii_lowercase();
    let special = matches!(
        scheme.as_str(),
        "http" | "https" | "ws" | "wss" | "ftp" | "file"
    );
    let after = &s[colon + 1..];
    let rest = if special {
        after.trim_start_matches(['/', '\\'])
    } else {
        after.strip_prefix("//")?
    };
    let end = rest
        .find(|c: char| matches!(c, '/' | '?' | '#') || (special && c == '\\'))
        .unwrap_or(rest.len());
    let mut authority = &rest[..end];
    if let Some(at) = authority.rfind('@') {
        authority = &authority[at + 1..];
    }
    let host = if authority.starts_with('[') {
        let close = authority.find(']')?;
        let after_bracket = &authority[close + 1..];
        if !(after_bracket.is_empty() || after_bracket.starts_with(':')) {
            return None;
        }
        &authority[..=close]
    } else {
        authority.split(':').next().unwrap_or("")
    };
    if host.is_empty() && special && scheme != "file" {
        return None;
    }
    // Forbidden host code points make the URL invalid
    let forbidden = |c: char| {
        c <= ' '
            || matches!(
                c,
                '#' | '%' | '/' | ':' | '<' | '>' | '?' | '@' | '\\' | '^' | '|' | '\u{7f}'
            )
    };
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    if host.starts_with('[') {
        if !bare
            .chars()
            .all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.')
        {
            return None;
        }
    } else if host.chars().any(|c| forbidden(c) || c == '[' || c == ']') {
        return None;
    }
    Some(if special {
        host.to_lowercase()
    } else {
        host.to_string()
    })
}

/// Is the host one of the domains or a subdomain of one? Only entries that are (or lie below) a registrable
/// domain count, so a public suffix such as "co.uk" or "github.io" in the list can never match a whole zone.
/// A host without a registrable domain (localhost, IP addresses) never matches.
pub fn host_matches<S: AsRef<str>>(host: &str, domains: &[S]) -> bool {
    let h = normalize_host(host);
    if h.is_empty() || registrable(&h).is_none() {
        return false;
    }
    domains.iter().any(|raw| {
        let d = normalize_host(raw.as_ref());
        !d.is_empty() && registrable(&d).is_some() && (h == d || h.ends_with(&format!(".{d}")))
    })
}

/// The code was issued for the page it is offered on.
pub fn matches_here(code: &Code, page_url: &str) -> bool {
    host_matches(&host_of(page_url), &code.domains)
}

/// The code clearly belongs to another service than this page: warning and masked digits instead of plain text.
pub fn foreign_here(code: &Code, page_url: &str) -> bool {
    !code.domains.is_empty() && !matches_here(code, page_url)
}

/// "123456" -> "••••56" (the last two characters stay visible so the user can tell codes apart).
pub fn mask_code(value: &str) -> String {
    let units: Vec<u16> = value.encode_utf16().collect();
    let keep = units.len().saturating_sub(2);
    "•".repeat(keep) + &String::from_utf16_lossy(&units[keep..])
}

/// Digits split into groups for reading: "482913" -> ["482", "913"], "12345678" -> ["1234", "5678"]. Codes of up
/// to 4 characters stay in one group; other lengths use groups of three from the left.
pub fn group_code(value: &str) -> Vec<String> {
    let units: Vec<u16> = value.encode_utf16().collect();
    if units.len() <= 4 {
        return if units.is_empty() {
            Vec::new()
        } else {
            vec![value.to_string()]
        };
    }
    let size = if units.len() % 3 != 0 && units.len() % 4 == 0 {
        4
    } else {
        3
    };
    units.chunks(size).map(String::from_utf16_lossy).collect()
}

/// What the suggestion bar shows for a code on this page.
pub fn display_code(code: &Code, page_url: &str) -> String {
    if foreign_here(code, page_url) {
        mask_code(&code.code)
    } else {
        code.code.clone()
    }
}

/// Is this a bank, payment or TAN code (never filled, submitted or copied without a click)? The companion sets
/// `finance` since 1.2; the service list and, for the extension's own mail codes, the subject in `preview` are
/// checked as well.
pub fn is_finance(code: &Code) -> bool {
    code.finance
        || code
            .service_id
            .as_deref()
            .is_some_and(|id| FINANCE.contains(&id.to_lowercase().as_str()))
        || code
            .preview
            .as_deref()
            .is_some_and(crate::policy::payment_context)
}

/// Finance, TAN, spam, unverified or used codes are never used without a click, whatever else is set.
fn blocked_from_auto(code: &Code) -> bool {
    !code.auto_submit
        || code.spam == Some(true)
        || code.verified == Some(false)
        || code.used
        || is_finance(code)
}

/// The site (registrable domain) a per-site setting is stored under, or `None` for pages without one (localhost,
/// IP addresses). Used for the "don't auto-submit on this site" list.
pub fn site_of(page_url: &str) -> Option<String> {
    registrable(&host_of(page_url))
}

/// Is the page on one of the sites listed (registrable domains, as stored by [`site_of`])?
pub fn site_listed<S: AsRef<str>>(page_url: &str, sites: &[S]) -> bool {
    let Some(site) = site_of(page_url) else {
        return false;
    };
    sites.iter().any(|s| normalize_host(s.as_ref()) == site)
}

/// Settings for [`should_auto_fill`] and [`should_auto_submit`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AutoSettings {
    /// Current time, epoch milliseconds.
    pub now: i64,
    /// Codes older than this are not filled in without a click.
    pub max_age_ms: i64,
    /// The user's "submit automatically" setting.
    pub auto_submit: bool,
    /// Sites (registrable domains) the user excluded from automatic submit.
    pub no_auto_submit_sites: Vec<String>,
}

impl Default for AutoSettings {
    fn default() -> Self {
        AutoSettings {
            now: 0,
            max_age_ms: AUTO_MAX_AGE_MS,
            auto_submit: true,
            no_auto_submit_sites: Vec::new(),
        }
    }
}

impl AutoSettings {
    /// Default settings at time `now`.
    pub fn at(now: i64) -> Self {
        AutoSettings {
            now,
            ..AutoSettings::default()
        }
    }
}

/// May this code be filled in on this page without a click?
pub fn should_auto_fill(code: &Code, page_url: &str, settings: &AutoSettings) -> bool {
    if blocked_from_auto(code) {
        return false;
    }
    if code.expires_at <= settings.now {
        return false;
    }
    if settings.now - code.received_at >= settings.max_age_ms {
        return false;
    }
    matches_here(code, page_url)
}

/// May this code be filled in AND the form be submitted on its own? Same rules as [`should_auto_fill`] plus the
/// user's "submit automatically" setting and the sites excluded from automatic submit.
pub fn should_auto_submit(code: &Code, page_url: &str, settings: &AutoSettings) -> bool {
    if !settings.auto_submit {
        return false;
    }
    if site_listed(page_url, &settings.no_auto_submit_sites) {
        return false;
    }
    should_auto_fill(code, page_url, settings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Source;

    const NOW: i64 = 1_800_000_000_000;
    const MIN: i64 = 60_000;

    /// A code as the service worker delivers it to content.js
    fn code() -> Code {
        Code {
            id: "sms:1".into(),
            code: "482913".into(),
            source: Source::Sms,
            from: "Contoso".into(),
            service_id: Some("contoso".into()),
            service_name: Some("Contoso".into()),
            domains: vec!["contoso.com".into()],
            auto_submit: true,
            finance: false,
            confidence: 1.0,
            received_at: NOW - MIN,
            added_at: NOW - MIN,
            expires_at: NOW + 9 * MIN,
            used: false,
            used_at: None,
            spam: None,
            verified: None,
            preview: None,
        }
    }
    fn with_domains(d: &[&str]) -> Code {
        Code {
            domains: d.iter().map(|s| s.to_string()).collect(),
            ..code()
        }
    }
    fn at() -> AutoSettings {
        AutoSettings::at(NOW)
    }
    fn reg(h: &str) -> Option<String> {
        registrable(h)
    }

    #[test]
    fn registrable_plain_sub_and_mail_domains() {
        assert_eq!(reg("login.contoso.com").as_deref(), Some("contoso.com"));
        assert_eq!(reg("contoso.com").as_deref(), Some("contoso.com"));
        assert_eq!(reg("LOGIN.Contoso.COM.").as_deref(), Some("contoso.com"));
        assert_eq!(
            reg("noreply@mail.contoso.com").as_deref(),
            Some("contoso.com")
        );
        assert_eq!(
            reg("x@mail.example.com.br").as_deref(),
            Some("example.com.br")
        );
        assert_eq!(reg("@email.discord.com").as_deref(), Some("discord.com"));
        assert_eq!(
            reg("https://Login.Contoso.com:8443/path").as_deref(),
            Some("contoso.com")
        );
        assert_eq!(reg("contoso.com:443").as_deref(), Some("contoso.com"));
    }

    #[test]
    fn registrable_multi_level_and_private_suffixes() {
        assert_eq!(reg("www.bbc.co.uk").as_deref(), Some("bbc.co.uk"));
        assert_eq!(reg("a.b.example.co.uk").as_deref(), Some("example.co.uk"));
        assert_eq!(
            reg("shop.example.com.au").as_deref(),
            Some("example.com.au")
        );
        assert_eq!(reg("foo.bar.com.au").as_deref(), Some("bar.com.au"));
        assert_eq!(reg("user.github.io").as_deref(), Some("user.github.io"));
        assert_eq!(reg("paypal.com.evil.io").as_deref(), Some("evil.io"));
        assert_ne!(reg("attacker.co.uk"), reg("victim.co.uk"));
    }

    #[test]
    fn registrable_none_for_suffixes_ips_and_single_labels() {
        for h in [
            "co.uk",
            "com",
            "github.io",
            "com.au",
            ".co.uk.",
            "withgoogle.com",
            "none",
            "",
        ] {
            assert_eq!(reg(h), None, "{h}");
        }
        for h in [
            "localhost",
            "127.0.0.1",
            "192.168.178.1",
            "192.168.1.10",
            "::1",
            "[::1]",
            "fe80::1",
            "0x7f.1",
            "1.2.3.4.5",
        ] {
            assert_eq!(reg(h), None, "{h}");
        }
        assert_eq!(reg("mailto:x"), None);
        assert_eq!(reg("a b.com"), None);
    }

    #[test]
    fn host_of_urls_and_bare_hosts() {
        assert_eq!(
            host_of("https://Login.Contoso.com:8443/path?x=1"),
            "login.contoso.com"
        );
        assert_eq!(host_of("login.contoso.com"), "login.contoso.com");
        assert_eq!(host_of("http://[::1]:3000/"), "[::1]");
        assert_eq!(host_of("not a url://"), "");
        assert_eq!(host_of(""), "");
        assert_eq!(host_of("https://user:pw@example.com./x"), "example.com");
    }

    #[test]
    fn subdomains_of_the_code_domain_are_allowed() {
        for page in [
            "https://contoso.com/",
            "https://login.contoso.com/x",
            "https://a.b.login.contoso.com",
            "login.contoso.com",
        ] {
            assert!(matches_here(&code(), page), "{page}");
        }
    }

    #[test]
    fn a_code_listed_for_a_subdomain_matches_that_subdomain_and_below_only() {
        let c = with_domains(&["signin.aws.amazon.com"]);
        assert!(matches_here(&c, "https://signin.aws.amazon.com/"));
        assert!(matches_here(&c, "https://eu.signin.aws.amazon.com/"));
        assert!(!matches_here(&c, "https://www.amazon.com/"));
    }

    #[test]
    fn lookalike_hosts_are_rejected() {
        let c = Code {
            service_id: Some("paypal".into()),
            ..with_domains(&["paypal.com"])
        };
        assert!(!matches_here(&c, "https://www.paypa1.com/signin"));
        assert!(foreign_here(&c, "https://www.paypa1.com/signin"));
        assert!(!matches_here(&c, "https://paypal.com.evil.io/"));
        assert!(!matches_here(&c, "https://www.paypal.com.evil.io/login"));
        assert!(foreign_here(&c, "https://paypal.com.evil.io/"));
        assert!(!matches_here(&code(), "https://evilcontoso.com/"));
        assert!(!matches_here(&code(), "https://contoso.com-login.io/"));
        assert!(!matches_here(&code(), "https://xn--cntoso-9ya.com/"));
    }

    #[test]
    fn co_uk_and_bare_public_suffixes() {
        let c = with_domains(&["example.co.uk"]);
        assert!(matches_here(&c, "https://login.example.co.uk/"));
        assert!(!matches_here(&c, "https://evil.co.uk/"));
        assert!(!matches_here(&c, "https://example.co.uk.evil.io/"));
        assert!(!matches_here(
            &with_domains(&["co.uk"]),
            "https://evil.co.uk/"
        ));
        assert!(!matches_here(
            &with_domains(&["github.io"]),
            "https://attacker.github.io/"
        ));
        assert!(!matches_here(
            &with_domains(&["com"]),
            "https://anything.com/"
        ));
        assert!(!matches_here(&with_domains(&[""]), "https://anything.com/"));
    }

    #[test]
    fn localhost_and_ip_pages_never_match_and_never_auto_submit() {
        for page in [
            "http://localhost:3000/",
            "http://127.0.0.1/",
            "http://[::1]/",
            "192.168.0.10",
        ] {
            for domains in [["contoso.com"], ["localhost"], ["127.0.0.1"]] {
                let c = with_domains(&domains);
                assert!(!matches_here(&c, page), "{page} {domains:?}");
                assert!(!should_auto_fill(&c, page, &at()), "{page} {domains:?}");
            }
        }
    }

    #[test]
    fn a_code_without_domains_is_not_foreign_but_never_matches() {
        let c = with_domains(&[]);
        assert!(!foreign_here(&c, "https://contoso.com/"));
        assert!(!matches_here(&c, "https://contoso.com/"));
        assert!(!should_auto_fill(&c, "https://contoso.com/", &at()));
        assert_eq!(display_code(&c, "https://contoso.com/"), "482913");
    }

    #[test]
    fn masking() {
        assert_eq!(display_code(&code(), "https://login.evil.io/"), "••••13");
        assert_eq!(
            display_code(&code(), "https://login.contoso.com/"),
            "482913"
        );
        assert_eq!(display_code(&code(), "http://localhost/"), "••••13");
        assert_eq!(mask_code("12"), "12");
        assert_eq!(mask_code("A1B2C3D4"), "••••••D4");
        assert_eq!(mask_code(""), "");
    }

    #[test]
    fn auto_fill_and_submit() {
        assert!(should_auto_fill(
            &code(),
            "https://login.contoso.com/",
            &at()
        ));
        assert!(should_auto_submit(
            &code(),
            "https://login.contoso.com/",
            &at()
        ));
        assert!(should_auto_submit(&code(), "login.contoso.com", &at()));
        let off = AutoSettings {
            auto_submit: false,
            ..at()
        };
        assert!(should_auto_fill(
            &code(),
            "https://login.contoso.com/",
            &off
        ));
        assert!(!should_auto_submit(
            &code(),
            "https://login.contoso.com/",
            &off
        ));
        assert!(!should_auto_fill(&code(), "https://login.evil.io/", &at()));
        assert!(!should_auto_submit(
            &code(),
            "https://paypal.com.evil.io/",
            &at()
        ));
    }

    #[test]
    fn finance_tan_spam_and_unverified_codes_are_never_automatic() {
        for id in [
            "paypal",
            "sparkasse",
            "n26",
            "revolut",
            "coinbase",
            "PayPal",
        ] {
            let c = Code {
                service_id: Some(id.into()),
                ..with_domains(&["bank.example"])
            };
            assert!(
                !should_auto_submit(&c, "https://login.bank.example/", &at()),
                "{id}"
            );
            assert!(
                !should_auto_fill(&c, "https://login.bank.example/", &at()),
                "{id}"
            );
        }
        for preview in [
            "Ihre mTAN für die Überweisung lautet 482913",
            "pushTAN: 482913",
            "Payment approval code 482913",
            "Zahlungsfreigabe 482913",
        ] {
            let c = Code {
                preview: Some(preview.into()),
                ..code()
            };
            assert!(
                !should_auto_submit(&c, "https://login.contoso.com/", &at()),
                "{preview}"
            );
        }
        assert!(!should_auto_submit(
            &Code {
                auto_submit: false,
                ..code()
            },
            "https://login.contoso.com/",
            &at()
        ));
        let ok = Code {
            preview: Some("Your Contoso security code".into()),
            ..code()
        };
        assert!(should_auto_submit(&ok, "https://login.contoso.com/", &at()));
        assert!(!should_auto_submit(
            &Code {
                spam: Some(true),
                ..code()
            },
            "https://login.contoso.com/",
            &at()
        ));
        assert!(!should_auto_fill(
            &Code {
                spam: Some(true),
                ..code()
            },
            "https://login.contoso.com/",
            &at()
        ));
        assert!(!should_auto_submit(
            &Code {
                verified: Some(false),
                ..code()
            },
            "https://login.contoso.com/",
            &at()
        ));
        assert!(should_auto_submit(
            &Code {
                verified: Some(true),
                ..code()
            },
            "https://login.contoso.com/",
            &at()
        ));
        assert!(should_auto_submit(
            &Code {
                verified: None,
                ..code()
            },
            "https://login.contoso.com/",
            &at()
        ));
    }

    #[test]
    fn stale_expired_or_used_codes_are_not_filled_in() {
        assert!(!should_auto_fill(
            &Code {
                received_at: NOW - 5 * MIN,
                ..code()
            },
            "https://contoso.com/",
            &at()
        ));
        assert!(should_auto_fill(
            &Code {
                received_at: NOW - 5 * MIN + 1,
                ..code()
            },
            "https://contoso.com/",
            &at()
        ));
        assert!(!should_auto_fill(
            &Code {
                expires_at: NOW,
                ..code()
            },
            "https://contoso.com/",
            &at()
        ));
        assert!(!should_auto_fill(
            &Code {
                used: true,
                ..code()
            },
            "https://contoso.com/",
            &at()
        ));
        assert!(!should_auto_fill(&code(), "https://evil.io/embed", &at()));
        assert!(!should_auto_fill(&code(), "", &at()));
    }

    #[test]
    fn finance_flag_from_the_companion() {
        let c = Code {
            finance: true,
            ..code()
        };
        assert!(!should_auto_fill(&c, "https://login.contoso.com/", &at()));
        assert!(!should_auto_submit(&c, "https://login.contoso.com/", &at()));
        assert!(is_finance(&c));
        assert!(!is_finance(&code()));
        assert!(is_finance(&Code {
            service_id: Some("paypal".into()),
            ..code()
        }));
        assert!(is_finance(&Code {
            preview: Some("pushTAN: 482913".into()),
            ..code()
        }));
        assert!(!is_finance(&Code {
            preview: Some("Your Contoso security code".into()),
            ..code()
        }));
    }

    #[test]
    fn per_site_no_auto_submit_list() {
        assert_eq!(
            site_of("https://login.contoso.com/x").as_deref(),
            Some("contoso.com")
        );
        assert_eq!(
            site_of("https://www.bbc.co.uk/").as_deref(),
            Some("bbc.co.uk")
        );
        assert_eq!(site_of("login.contoso.com").as_deref(), Some("contoso.com"));
        assert_eq!(site_of("http://localhost:3000/"), None);
        assert_eq!(site_of("http://127.0.0.1/"), None);
        assert_eq!(site_of(""), None);

        let s = AutoSettings {
            no_auto_submit_sites: vec!["contoso.com".into()],
            ..at()
        };
        assert!(should_auto_fill(&code(), "https://login.contoso.com/", &s));
        assert!(!should_auto_submit(
            &code(),
            "https://login.contoso.com/",
            &s
        ));
        assert!(!should_auto_submit(&code(), "https://contoso.com/", &s));

        let c = with_domains(&["contoso.com", "contoso-login.net"]);
        let other = AutoSettings {
            no_auto_submit_sites: vec!["fabrikam.com".into()],
            ..at()
        };
        assert!(should_auto_submit(&c, "https://login.contoso.com/", &other));
        assert!(should_auto_submit(&c, "https://contoso-login.net/", &s));
        assert!(!site_listed(
            "https://contoso.com.evil.io/",
            &["contoso.com"]
        ));
        assert!(!site_listed("https://evilcontoso.com/", &["contoso.com"]));
        assert!(site_listed("https://LOGIN.Contoso.com/", &["Contoso.COM"]));
        assert!(!site_listed("http://localhost/", &["localhost"]));
        let empty = AutoSettings {
            auto_submit: false,
            ..at()
        };
        assert!(!should_auto_submit(&code(), "https://contoso.com/", &empty));
        let junk = AutoSettings {
            no_auto_submit_sites: vec![String::new()],
            ..at()
        };
        assert!(should_auto_submit(
            &code(),
            "https://login.contoso.com/",
            &junk
        ));
    }

    #[test]
    fn group_code_for_reading() {
        let g = |s: &str| group_code(s);
        assert_eq!(g("482913"), ["482", "913"]);
        assert_eq!(g("12345678"), ["1234", "5678"]);
        assert_eq!(g("1234567"), ["123", "456", "7"]);
        assert_eq!(g("12345"), ["123", "45"]);
        assert_eq!(g("1234"), ["1234"]);
        assert_eq!(g("A1B2C3D4E"), ["A1B", "2C3", "D4E"]);
        assert!(g("").is_empty());
    }
}
