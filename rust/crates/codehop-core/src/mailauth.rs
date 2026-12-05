//! Is the sender domain of a mail genuine (protection against forged "From:" lines)?
//!
//! Port of `companion/src/mailauth.js` (the extension ran a generated copy, `MailAuth.kt` a Kotlin port with the
//! same rules). Only the TOPMOST Authentication-Results header counts: the user's own mail provider (Gmail /
//! Outlook) added it; headers further down can be written by the sender. Each header is read token by token, so
//! text a sender controls (the local part in smtp.mailfrom, the domain named in an SPF comment) can never pose as
//! "dmarc=pass". DMARC and DKIM are checked for the From domain (relaxed alignment: the same registrable domain).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::js::{is_line_terminator, is_space_char, trim};
use crate::origin::registrable;

/// One result of an Authentication-Results header: `method=result prop=value ...`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthResult {
    /// Lower case, without a version suffix ("dkim/1" -> "dkim").
    pub method: String,
    /// Lower case, unquoted.
    pub result: String,
    /// Property name (lower case) -> value (lower case, unquoted); the first occurrence of a name wins.
    pub props: BTreeMap<String, String>,
}

fn is_key_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')
}

/// `([a-z0-9_.-]+(?:\/[0-9]+)?)\s*=\s*("(?:[^"\\]|\\.)*"|[^\s";]+)` (case-insensitive) at `p`:
/// `(end, key, value)`.
fn token_at(b: &[char], p: usize) -> Option<(usize, String, String)> {
    let key_len = b[p..].iter().take_while(|&&c| is_key_char(c)).count();
    if key_len == 0 {
        return None;
    }
    let key_end = p + key_len;
    let value_from = |q: usize| -> Option<(usize, usize)> {
        // \s*=\s*value -> (value start, value end)
        let mut i = q + b[q..].iter().take_while(|&&c| is_space_char(c)).count();
        if b.get(i) != Some(&'=') {
            return None;
        }
        i += 1;
        i += b[i..].iter().take_while(|&&c| is_space_char(c)).count();
        let start = i;
        if b.get(i) == Some(&'"') {
            let mut j = i + 1;
            loop {
                match b.get(j) {
                    None => return None,
                    Some('"') => return Some((start, j + 1)),
                    Some('\\') => match b.get(j + 1) {
                        Some(&c) if !is_line_terminator(c) => j += 2,
                        _ => return None,
                    },
                    Some(_) => j += 1,
                }
            }
        }
        let len = b[i..]
            .iter()
            .take_while(|&&c| !is_space_char(c) && c != '"' && c != ';')
            .count();
        (len > 0).then_some((start, start + len))
    };
    // Optional version "/1": tried first (greedy), then without it
    let version = (b.get(key_end) == Some(&'/'))
        .then(|| {
            b[key_end + 1..]
                .iter()
                .take_while(|c| c.is_ascii_digit())
                .count()
        })
        .filter(|&n| n > 0)
        .map(|n| key_end + 1 + n);
    let (key_stop, (vs, ve)) = version
        .and_then(|v| value_from(v).map(|r| (v, r)))
        .or_else(|| value_from(key_end).map(|r| (key_end, r)))?;
    Some((
        ve,
        b[p..key_stop].iter().collect(),
        b[vs..ve].iter().collect(),
    ))
}

/// `"..."` -> its content with `\x` escapes resolved; lower case either way.
fn unquote(v: &str) -> String {
    let Some(inner) = v.strip_prefix('"') else {
        return v.to_lowercase();
    };
    let inner: Vec<char> = inner.chars().collect();
    let inner = &inner[..inner.len().saturating_sub(1)];
    let mut out = String::with_capacity(inner.len());
    let mut i = 0;
    while i < inner.len() {
        if inner[i] == '\\' && i + 1 < inner.len() && !is_line_terminator(inner[i + 1]) {
            out.push(inner[i + 1]);
            i += 2;
        } else {
            out.push(inner[i]);
            i += 1;
        }
    }
    out.to_lowercase()
}

/// Splits one Authentication-Results header (RFC 8601) into its results. Comments in parentheses are dropped and
/// every result is read token by token. The authserv-id block and blocks that do not start with `method=result`
/// are skipped.
pub fn parse_auth_results(header: &str) -> Vec<AuthResult> {
    // 1) Drop comments, keep quoted strings intact
    let s: Vec<char> = header.chars().collect();
    let mut text: Vec<char> = Vec::with_capacity(s.len());
    let mut depth = 0u32;
    let mut quoted = false;
    let mut i = 0;
    while i < s.len() {
        let ch = s[i];
        if quoted {
            text.push(ch);
            if ch == '\\' && i + 1 < s.len() {
                i += 1;
                text.push(s[i]);
            } else if ch == '"' {
                quoted = false;
            }
        } else if depth > 0 {
            match ch {
                '\\' => i += 1,
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
        } else if ch == '(' {
            depth = 1;
            text.push(' ');
        } else {
            if ch == '"' {
                quoted = true;
            }
            text.push(ch);
        }
        i += 1;
    }

    // 2) Split into "method=result prop=value ..." blocks at semicolons outside quotes
    let mut blocks: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for (j, &ch) in text.iter().enumerate() {
        if ch == '"' && (j == 0 || text[j - 1] != '\\') {
            quoted = !quoted;
        }
        if ch == ';' && !quoted {
            blocks.push(std::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
    }
    blocks.push(cur);

    // 3) Each block: the first token is method=result (the authserv-id block has none), the rest are properties
    let mut out = Vec::new();
    for block in &blocks {
        let b: Vec<char> = trim(block).chars().collect();
        let mut tokens: Vec<(usize, String, String)> = Vec::new();
        let mut p = 0;
        while p < b.len() {
            match token_at(&b, p) {
                Some((end, key, value)) => {
                    tokens.push((p, key, value));
                    p = end;
                }
                None => p += 1,
            }
        }
        let Some((first_at, key, value)) = tokens.first() else {
            continue;
        };
        if *first_at != 0 {
            continue; // authserv-id or junk
        }
        let method = key.to_lowercase();
        let method = match method.rfind('/') {
            Some(slash)
                if slash + 1 < method.len()
                    && method[slash + 1..].bytes().all(|c| c.is_ascii_digit()) =>
            {
                method[..slash].to_string()
            }
            _ => method,
        };
        let mut props = BTreeMap::new();
        for (_, k, v) in &tokens[1..] {
            props.entry(k.to_lowercase()).or_insert_with(|| unquote(v));
        }
        out.push(AuthResult {
            method,
            result: unquote(value),
            props,
        });
    }
    out
}

/// Registrable domain of header.d / header.i / header.from ("@mail.example.com", "user@example.com",
/// "example.com").
fn domain_of(value: Option<&String>) -> Option<String> {
    let v = value.filter(|v| !v.is_empty())?;
    registrable(v.rsplit('@').next().unwrap_or(v))
}

/// Checks whether a mail's sender domain is genuine.
/// `auth_results`: all Authentication-Results headers, topmost first. `from_domain`: registrable domain of the
/// From address.
pub fn sender_verified<S: AsRef<str>>(auth_results: &[S], from_domain: Option<&str>) -> bool {
    let Some(from_domain) = from_domain.filter(|d| !d.is_empty()) else {
        return false;
    };
    let Some(top) = auth_results.first() else {
        return false;
    };
    let results = parse_auth_results(top.as_ref());
    let aligned =
        |r: &AuthResult, key: &str| domain_of(r.props.get(key)).as_deref() == Some(from_domain);

    // dmarc=pass header.from=example.com
    if results
        .iter()
        .any(|r| r.method == "dmarc" && r.result == "pass" && aligned(r, "header.from"))
    {
        return true;
    }
    // dkim=pass header.d=example.com or header.i=@mail.example.com (relaxed alignment: same registrable domain)
    if results.iter().any(|r| {
        r.method == "dkim"
            && r.result == "pass"
            && (aligned(r, "header.d") || aligned(r, "header.i"))
    }) {
        return true;
    }
    // For mail from its own systems Microsoft sometimes writes only "dmarc=bestguesspass" plus "compauth=pass"
    let compauth = results
        .iter()
        .any(|r| r.method == "compauth" && r.result == "pass");
    let best_guess = results
        .iter()
        .any(|r| r.method == "dmarc" && r.result == "bestguesspass" && aligned(r, "header.from"));
    compauth && best_guess
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(p: &[(&str, &str)]) -> BTreeMap<String, String> {
        p.iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn drops_comments_and_the_authserv_id_and_reads_properties() {
        let r = parse_auth_results(
            r#"mx.google.com; spf=pass (google.com: dmarc=pass header.from=x.com) smtp.mailfrom=a@b.com; dmarc=pass (p=NONE) header.from="Example.COM""#,
        );
        assert_eq!(
            r,
            vec![
                AuthResult {
                    method: "spf".into(),
                    result: "pass".into(),
                    props: props(&[("smtp.mailfrom", "a@b.com")])
                },
                AuthResult {
                    method: "dmarc".into(),
                    result: "pass".into(),
                    props: props(&[("header.from", "example.com")])
                },
            ]
        );
    }

    #[test]
    fn tolerates_garbage() {
        assert!(parse_auth_results("").is_empty());
        assert!(parse_auth_results("((( unbalanced").is_empty());
        assert!(parse_auth_results("\"unterminated; dmarc=pass").is_empty());
    }

    #[test]
    fn versions_quotes_and_first_property_wins() {
        let r =
            parse_auth_results(r#"x; DKIM/1 = "PA\"SS" header.d=A.com header.d=b.com; arc=pass"#);
        assert_eq!(r[0].method, "dkim");
        assert_eq!(r[0].result, "pa\"ss");
        assert_eq!(r[0].props, props(&[("header.d", "a.com")]));
        assert_eq!(r[1].method, "arc");
        // A version without digits is part of nothing: the token starts later, so the block is skipped
        assert!(parse_auth_results("dkim/x=pass").is_empty());
        // Junk before the first token: skipped
        assert!(parse_auth_results("foo bar=baz").is_empty());
    }

    #[test]
    fn sender_verified_rules() {
        assert!(!sender_verified::<&str>(&[], Some("example.com")));
        assert!(!sender_verified(
            &["x; dmarc=pass header.from=example.com"],
            None
        ));
        assert!(!sender_verified(
            &["x; dmarc=pass header.from=example.com"],
            Some("")
        ));
        assert!(sender_verified(
            &["x; dmarc=pass header.from=mail.example.com"],
            Some("example.com")
        ));
        assert!(sender_verified(
            &["x; dkim=pass header.i=@a.example.com"],
            Some("example.com")
        ));
        assert!(!sender_verified(
            &["x; dkim=pass header.i=@"],
            Some("example.com")
        ));
        assert!(sender_verified(
            &["x; dmarc=bestguesspass header.from=example.com; compauth=pass"],
            Some("example.com")
        ));
        assert!(!sender_verified(
            &["x; dmarc=bestguesspass header.from=example.com"],
            Some("example.com")
        ));
    }
}
