//! Finds one-time codes (OTP / 2FA / confirmation codes) in SMS or mail text.
//!
//! Port of `companion/src/extract.js`, the canonical extractor (the extension ran a generated copy of it,
//! `Extract.kt` a Kotlin port). The JavaScript regular expressions use look-behind, which the `regex` crate does
//! not have, and JavaScript semantics (UTF-16 indices, `\s`, `\b`, `i` case folding) decide edge cases, so every
//! pattern is matched by hand here, on UTF-16 code units, giving the same result as `extract.js` on every input
//! (checked by a differential test against the JavaScript on generated texts).
//!
//! Order:
//!  1. Standard format for origin-bound codes (WebOTP): last line "@example.com #123456"
//!  2. Keyword heuristic: candidates near words such as "Code", "Bestätigungscode", "verification" ...
//!  3. Fallback: exactly one unambiguous block of 4-8 digits in a short message
//!
//! Differences to `Extract.kt`, all resolved to the companion's behaviour: the Kotlin port collapsed every run of
//! blanks (same effect), compared the trimmed line instead of scanning around the candidate for "alone on its line"
//! (differs for lines with other whitespace), searched all kept candidates for overlaps instead of only the last one
//! (can keep a different candidate in rare overlap chains), used Java's ASCII-only `\s` and Unicode `\b`, and read the
//! year from the device clock. Here the current year is a parameter: [`extract_code`] takes epoch milliseconds and
//! uses the UTC year, where the companion used the local year (they differ only around New Year).

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::js::{canon, is_digit, is_space, is_upper, is_word, starts_with_ascii_ci, trim_units};

/// Words that mark a nearby number as a code. Matched case-insensitively anywhere, also inside longer words.
pub const KEYWORDS: &[&str] = &[
    // German
    "code",
    "bestätigungscode",
    "bestaetigungscode",
    "sicherheitscode",
    "verifizierungscode",
    "verifikationscode",
    "einmalcode",
    "einmalkennwort",
    "einmalpasswort",
    "anmeldecode",
    "zugangscode",
    "freigabecode",
    "aktivierungscode",
    "prüfcode",
    "pruefcode",
    "kennwort",
    "tan",
    "mtan",
    "smstan",
    "pin",
    "otp",
    "passcode",
    "bestätigungsnummer",
    // English
    "verification",
    "verify",
    "security code",
    "login code",
    "sign-in code",
    "sign in code",
    "one-time",
    "one time",
    "authentication",
    "auth code",
    "confirmation code",
    "access code",
    "passcode",
    "password",
    "2fa",
    "two-factor",
    // other languages
    "código",
    "codigo",
    "kod",
    "kód",
    "codice",
    "cod",
    "koodi",
    "kode",
    "κωδικός",
    "код",
    "pincode",
    "verificatiecode",
];

/// How a code was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Origin-bound code from a WebOTP line ("@example.com #123456").
    #[serde(rename = "webotp")]
    WebOtp,
    /// "G-123456": only the digits are the code.
    Prefixed,
    /// "123 456" or "123-456".
    Split,
    /// A plain block of 4-8 digits.
    Digits,
    /// Upper-case letters and digits, 5-10 characters.
    Alnum,
}

impl Kind {
    /// The name used in JSON and by the JavaScript original.
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::WebOtp => "webotp",
            Kind::Prefixed => "prefixed",
            Kind::Split => "split",
            Kind::Digits => "digits",
            Kind::Alnum => "alnum",
        }
    }

    /// Overlapping candidates: the more specific kind wins (prefixed > split > digits > alnum).
    fn prio(self) -> u8 {
        match self {
            Kind::WebOtp => 5,
            Kind::Prefixed => 4,
            Kind::Split => 3,
            Kind::Digits => 2,
            Kind::Alnum => 1,
        }
    }
}

/// A code found in a text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    /// The code as it is filled in (for a split code without the space or hyphen).
    pub code: String,
    /// 0..1, rounded to two decimals.
    pub confidence: f64,
    pub kind: Kind,
    /// Lower-case domain of a WebOTP line, the site the code is bound to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_domain: Option<String>,
}

/// The calendar year (UTC) of a point in time given as epoch milliseconds.
pub fn year_of(epoch_ms: i64) -> i32 {
    // Civil-from-days (Howard Hinnant's algorithm), valid for the whole i64 millisecond range used here
    let days = epoch_ms.div_euclid(86_400_000);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    year as i32
}

/// Finds a code in `text` (for mail: subject + "\n" + body). `now_ms` only supplies the current year: a 4-digit
/// number that is the current year or a neighbour of it (a footer "© 2026") is almost never a code.
pub fn extract_code(text: &str, now_ms: i64) -> Option<Found> {
    extract_code_for_year(text, year_of(now_ms))
}

/// [`extract_code`] with the current year given directly.
pub fn extract_code_for_year(text: &str, current_year: i32) -> Option<Found> {
    let t = normalize_units(text);
    if t.is_empty() {
        return None;
    }

    // 1) WebOTP format in the last line
    // t is trimmed, so its last line is never blank: no need to split the whole text into lines
    let last_start = t.iter().rposition(|&u| u == NL).map_or(0, |i| i + 1);
    if let Some((code, domain)) = webotp(trim_units(&t[last_start..])) {
        return Some(Found {
            code,
            confidence: 1.0,
            kind: Kind::WebOtp,
            origin_domain: Some(domain),
        });
    }

    let ct: Vec<u16> = t.iter().map(|&u| canon(u)).collect();
    let keywords = keyword_positions(&t, &ct);
    let mut cands = collect_candidates(&t);
    if cands.is_empty() {
        return None;
    }
    for c in &mut cands {
        c.score = score_candidate(c, &t, &keywords, current_year);
    }
    // Stable, like Array.prototype.sort: equal scores keep text order
    cands.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    // Without a keyword, accept only when the message is short and the candidate is unambiguous
    if keywords.is_empty() {
        let mut numeric = cands.iter().filter(|c| c.kind != Kind::Alnum);
        if let (Some(only), None) = (numeric.next(), numeric.next())
            && t.len() <= 220
            && only.score >= 3.0
        {
            return Some(Found {
                code: only.code(),
                confidence: 0.5,
                kind: only.kind,
                origin_domain: None,
            });
        }
        return None;
    }

    let top = &cands[0];
    if top.score < 5.0 {
        return None;
    }
    if top.kind == Kind::Alnum && top.score < 6.0 {
        return None;
    }
    let mut confidence = (top.score / 12.0).min(1.0);
    if let Some(second) = cands.get(1)
        && second.score >= top.score - 1.0
        && second.code != top.code
    {
        confidence *= 0.6;
    }
    Some(Found {
        code: top.code(),
        confidence: (confidence * 100.0).round() / 100.0,
        kind: top.kind,
        origin_domain: None,
    })
}

/// The text as the extractor reads it: line breaks unified, zero-width characters removed, every run of blanks
/// and tabs made one space, trimmed.
pub fn normalize(text: &str) -> String {
    String::from_utf16_lossy(&normalize_units(text))
}

const NL: u16 = b'\n' as u16;
const CR: u16 = b'\r' as u16;
const SP: u16 = b' ' as u16;
const TAB: u16 = b'\t' as u16;

fn normalize_units(text: &str) -> Vec<u16> {
    let mut out: Vec<u16> = Vec::with_capacity(text.len());
    let mut units = text.encode_utf16().peekable();
    while let Some(u) = units.next() {
        match u {
            // \r\n? -> \n
            CR => {
                if units.peek() == Some(&NL) {
                    units.next();
                }
                out.push(NL);
            }
            // [​-‍﻿] removed
            0x200b..=0x200d | 0xfeff => {}
            // [ \t]{2,}|\t -> ' ': every run of blanks and tabs becomes one space (after the removal above, so
            // blanks around a removed zero-width character join one run)
            SP | TAB => {
                // Every space in `out` was pushed here, so a trailing one means the run is still open
                if out.last() != Some(&SP) {
                    out.push(SP);
                }
            }
            _ => out.push(u),
        }
    }
    let trimmed = trim_units(&out);
    if trimmed.len() == out.len() {
        out
    } else {
        trimmed.to_vec()
    }
}

// ---------------------------------------------------------------------------------------------- WebOTP

fn is_host_unit(u: u16) -> bool {
    u < 128 && ((u as u8).is_ascii_alphanumeric() || u == u16::from(b'.') || u == u16::from(b'-'))
}

fn is_ascii_letter(u: u16) -> bool {
    u < 128 && (u as u8).is_ascii_alphabetic()
}

/// `[a-z0-9.-]+\.[a-z]{2,}` (case-insensitive) for a maximal run of host characters: a dot with at least one
/// character before it and only letters, at least two, after it.
fn valid_web_host(h: &[u16]) -> bool {
    match h.iter().rposition(|&u| u == u16::from(b'.')) {
        Some(dot) if dot >= 1 => {
            let tld = &h[dot + 1..];
            tld.len() >= 2 && tld.iter().all(|&u| is_ascii_letter(u))
        }
        _ => false,
    }
}

/// `^@([a-z0-9.-]+\.[a-z]{2,})\s+#([A-Za-z0-9-]{3,12})(?:\s+@([a-z0-9.-]+\.[a-z]{2,}))?\s*$` (case-insensitive).
fn webotp(s: &[u16]) -> Option<(String, String)> {
    if s.first() != Some(&u16::from(b'@')) {
        return None;
    }
    let host_end = 1 + s[1..].iter().take_while(|&&u| is_host_unit(u)).count();
    let host = &s[1..host_end];
    if !valid_web_host(host) {
        return None;
    }
    let mut i = host_end;
    let ws = s[i..].iter().take_while(|&&u| is_space(u)).count();
    if ws == 0 {
        return None;
    }
    i += ws;
    if s.get(i) != Some(&u16::from(b'#')) {
        return None;
    }
    let code_start = i + 1;
    let code_len = s[code_start..]
        .iter()
        .take_while(|&&u| u < 128 && ((u as u8).is_ascii_alphanumeric() || u == u16::from(b'-')))
        .count();
    if !(3..=12).contains(&code_len) {
        return None;
    }
    let rest = &s[code_start + code_len..];
    if !rest.iter().all(|&u| is_space(u)) {
        // (?:\s+@host)?\s*$
        let ws = rest.iter().take_while(|&&u| is_space(u)).count();
        if ws == 0 || rest.get(ws) != Some(&u16::from(b'@')) {
            return None;
        }
        let h2_start = ws + 1;
        let h2_len = rest[h2_start..]
            .iter()
            .take_while(|&&u| is_host_unit(u))
            .count();
        if !valid_web_host(&rest[h2_start..h2_start + h2_len]) {
            return None;
        }
        if !rest[h2_start + h2_len..].iter().all(|&u| is_space(u)) {
            return None;
        }
    }
    let code = String::from_utf16_lossy(&s[code_start..code_start + code_len]);
    let domain = String::from_utf16_lossy(host).to_ascii_lowercase();
    Some((code, domain))
}

// ---------------------------------------------------------------------------------------------- keywords

enum Tok {
    Unit(u16), // canonicalised
    Spaces,    // \s+
}

/// The keywords compiled once: their units, and per first unit (all keywords start with a letter or digit) the
/// keywords that start with it, in [`KEYWORDS`] order.
struct Keywords {
    patterns: Vec<Vec<Tok>>,
    ascii: Vec<Vec<usize>>,
    other: Vec<(u16, Vec<usize>)>,
}

impl Keywords {
    fn starting_with(&self, first: u16) -> &[usize] {
        if first < 128 {
            &self.ascii[usize::from(first)]
        } else {
            self.other
                .iter()
                .find(|(u, _)| *u == first)
                .map_or(&[], |(_, list)| list.as_slice())
        }
    }
}

fn keywords() -> &'static Keywords {
    static KW: OnceLock<Keywords> = OnceLock::new();
    KW.get_or_init(|| {
        let patterns: Vec<Vec<Tok>> = KEYWORDS
            .iter()
            .map(|k| {
                k.encode_utf16()
                    .map(|u| {
                        if u == SP {
                            Tok::Spaces
                        } else {
                            Tok::Unit(canon(u))
                        }
                    })
                    .collect()
            })
            .collect();
        let mut ascii = vec![Vec::new(); 128];
        let mut other: Vec<(u16, Vec<usize>)> = Vec::new();
        for (i, p) in patterns.iter().enumerate() {
            let Some(Tok::Unit(first)) = p.first() else {
                continue;
            };
            if *first < 128 {
                ascii[usize::from(*first)].push(i);
            } else if let Some((_, list)) = other.iter_mut().find(|(u, _)| u == first) {
                list.push(i);
            } else {
                other.push((*first, vec![i]));
            }
        }
        Keywords {
            patterns,
            ascii,
            other,
        }
    })
}

/// End of keyword `p` matched at `at`, if it matches there. `ct` is the canonicalised text.
fn keyword_at(t: &[u16], ct: &[u16], at: usize, p: &[Tok]) -> Option<usize> {
    let mut i = at;
    for tok in p {
        match *tok {
            Tok::Unit(c) => {
                if ct.get(i) != Some(&c) {
                    return None;
                }
                i += 1;
            }
            Tok::Spaces => {
                let run = t[i..].iter().take_while(|&&u| is_space(u)).count();
                if run == 0 {
                    return None;
                }
                i += run;
            }
        }
    }
    Some(i)
}

/// Keyword matches as `(index, end)`, left to right without overlaps. Like the alternation in the original, the
/// first keyword in [`KEYWORDS`] order that matches at a position wins (not the longest). Also matches inside
/// longer words ("Postleitzahlcode", "barcode"): there is no word-boundary check.
fn keyword_positions(t: &[u16], ct: &[u16]) -> Vec<(usize, usize)> {
    let kw = keywords();
    let mut out = Vec::new();
    let mut i = 0;
    while i < t.len() {
        let hit = kw
            .starting_with(ct[i])
            .iter()
            .find_map(|&k| keyword_at(t, ct, i, &kw.patterns[k]));
        match hit {
            Some(end) => {
                out.push((i, end));
                i = end;
            }
            None => i += 1,
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------- candidates

struct Cand {
    code: Vec<u16>,
    kind: Kind,
    index: usize,
    end: usize,
    score: f64,
}

impl Cand {
    fn code(&self) -> String {
        String::from_utf16_lossy(&self.code)
    }
}

fn digit_run(t: &[u16], at: usize) -> usize {
    t.get(at..)
        .map_or(0, |s| s.iter().take_while(|&&u| is_digit(u)).count())
}

fn is_sep_punct(u: u16) -> bool {
    matches!(u, 0x2e | 0x2c | 0x3a | 0x2f | 0x2d) // . , : / -
}

/// `(?<!\d[.,:/-]|...)`: true when the candidate is NOT preceded by a digit and a separator ("1.2345").
fn after_number_and_separator(t: &[u16], p: usize) -> bool {
    p >= 2 && is_sep_punct(t[p - 1]) && is_digit(t[p - 2])
}

/// `(?!\d|[.,:/-]\d|\s?(?:€|eur|usd|\$|%...))` at `r`: true when the look-ahead fails.
fn followed_by_number_or_unit(t: &[u16], r: usize, time_units: bool) -> bool {
    if t.get(r).is_some_and(|&u| is_digit(u)) {
        return true;
    }
    if t.get(r).is_some_and(|&u| is_sep_punct(u)) && t.get(r + 1).is_some_and(|&u| is_digit(u)) {
        return true;
    }
    unit_at(t, r, time_units)
        || (t.get(r).is_some_and(|&u| is_space(u)) && unit_at(t, r + 1, time_units))
}

fn unit_at(t: &[u16], at: usize, time_units: bool) -> bool {
    let Some(&u) = t.get(at) else { return false };
    if u == 0x20ac || u == u16::from(b'$') || u == u16::from(b'%') {
        return true;
    }
    if starts_with_ascii_ci(t, at, "eur") || starts_with_ascii_ci(t, at, "usd") {
        return true;
    }
    if time_units {
        // uhr\b|h\b|min\b
        for w in ["uhr", "h", "min"] {
            if starts_with_ascii_ci(t, at, w) && !t.get(at + w.len()).is_some_and(|&v| is_word(v)) {
                return true;
            }
        }
    }
    false
}

/// `\b[A-Z]{1,3}-(\d{4,8})\b`: (end of match, digits start).
fn prefixed_at(t: &[u16], p: usize) -> Option<(usize, usize)> {
    if !is_upper(t[p]) || (p > 0 && is_word(t[p - 1])) {
        return None;
    }
    let letters = t[p..].iter().take_while(|&&u| is_upper(u)).count();
    if letters > 3 || t.get(p + letters) != Some(&u16::from(b'-')) {
        return None;
    }
    let ds = p + letters + 1;
    let d = digit_run(t, ds);
    if !(4..=8).contains(&d) {
        return None;
    }
    let de = ds + d;
    if t.get(de).is_some_and(|&u| is_word(u)) {
        return None;
    }
    Some((de, ds))
}

/// `(?<!\d[.,:/-]|[\d+])(\d{3,4})[  -](\d{3,4})(?!\d|[.,:/-]\d|\s?(?:€|eur|usd|\$|%))`:
/// (end of match, separator index, second group start).
fn split_at(t: &[u16], p: usize) -> Option<(usize, usize, usize)> {
    if !is_digit(t[p]) {
        return None;
    }
    if p > 0 && (is_digit(t[p - 1]) || t[p - 1] == u16::from(b'+'))
        || after_number_and_separator(t, p)
    {
        return None;
    }
    let d1 = digit_run(t, p);
    if d1 != 3 && d1 != 4 {
        return None;
    }
    let sep = p + d1;
    if !matches!(t.get(sep), Some(&(0x20 | 0xa0 | 0x2d))) {
        return None;
    }
    let g2 = sep + 1;
    let d2 = digit_run(t, g2);
    if d2 != 3 && d2 != 4 {
        return None;
    }
    let r = g2 + d2;
    if followed_by_number_or_unit(t, r, false) {
        return None;
    }
    Some((r, sep, g2))
}

/// `(?<!\d[.,:/-]|[\d+#€$])(\d{4,8})(?!\d|[.,:/-]\d|\s?(?:€|eur|usd|\$|%|uhr\b|h\b|min\b))`: end of match.
fn digits_at(t: &[u16], p: usize) -> Option<usize> {
    if !is_digit(t[p]) {
        return None;
    }
    if p > 0 && matches!(t[p - 1], 0x30..=0x39 | 0x2b | 0x23 | 0x20ac | 0x24)
        || after_number_and_separator(t, p)
    {
        return None;
    }
    let d = digit_run(t, p);
    if !(4..=8).contains(&d) {
        return None;
    }
    let r = p + d;
    if followed_by_number_or_unit(t, r, true) {
        return None;
    }
    Some(r)
}

/// `\b(?=[A-Z0-9]*\d)(?=[A-Z0-9]*[A-Z])([A-Z0-9]{5,10})\b`: end of match.
fn alnum_at(t: &[u16], p: usize) -> Option<usize> {
    if !(is_upper(t[p]) || is_digit(t[p])) || (p > 0 && is_word(t[p - 1])) {
        return None;
    }
    let run = &t[p..p + t[p..]
        .iter()
        .take_while(|&&u| is_upper(u) || is_digit(u))
        .count()];
    if !(5..=10).contains(&run.len()) {
        return None;
    }
    let e = p + run.len();
    if t.get(e).is_some_and(|&u| is_word(u)) {
        return None;
    }
    if !run.iter().any(|&u| is_digit(u)) || !run.iter().any(|&u| is_upper(u)) {
        return None;
    }
    Some(e)
}

/// All candidates of one pattern, scanned like a global regular expression: after a match the search goes on at
/// its end.
fn scan(t: &[u16], mut at: impl FnMut(usize) -> Option<(usize, Cand)>) -> Vec<Cand> {
    let mut out = Vec::new();
    let mut p = 0;
    while p < t.len() {
        match at(p) {
            Some((end, c)) => {
                out.push(c);
                p = end;
            }
            None => p += 1,
        }
    }
    out
}

fn collect_candidates(t: &[u16]) -> Vec<Cand> {
    let mut cands = Vec::new();
    // Prefixed codes such as "G-123456" (Google): only the digits are filled in
    cands.extend(scan(t, |p| {
        prefixed_at(t, p).map(|(end, ds)| {
            (
                end,
                Cand {
                    code: t[ds..end].to_vec(),
                    kind: Kind::Prefixed,
                    index: p,
                    end,
                    score: 0.0,
                },
            )
        })
    }));
    // Numbers with a space or hyphen in the middle, e.g. "123 456" or "123-456"
    cands.extend(scan(t, |p| {
        split_at(t, p).map(|(end, sep, g2)| {
            let mut code = t[p..sep].to_vec();
            code.extend_from_slice(&t[g2..end]);
            (
                end,
                Cand {
                    code,
                    kind: Kind::Split,
                    index: p,
                    end,
                    score: 0.0,
                },
            )
        })
    }));
    // Plain number with 4-8 digits
    cands.extend(scan(t, |p| {
        digits_at(t, p).map(|end| {
            (
                end,
                Cand {
                    code: t[p..end].to_vec(),
                    kind: Kind::Digits,
                    index: p,
                    end,
                    score: 0.0,
                },
            )
        })
    }));
    // Alphanumeric (at least one digit and one letter), 5-10 characters, upper case only
    cands.extend(scan(t, |p| {
        alnum_at(t, p).map(|end| {
            (
                end,
                Cand {
                    code: t[p..end].to_vec(),
                    kind: Kind::Alnum,
                    index: p,
                    end,
                    score: 0.0,
                },
            )
        })
    }));

    // Overlapping candidates: prefer the more specific kind (prefixed > split > digits > alnum)
    cands.sort_by(|a, b| {
        a.index
            .cmp(&b.index)
            .then(b.kind.prio().cmp(&a.kind.prio()))
    });
    let mut result: Vec<Cand> = Vec::with_capacity(cands.len());
    for c in cands {
        // result stays sorted and free of overlaps and no kept candidate starts after c, so only the last one can
        // overlap c: one comparison instead of a search through all of them (linear instead of quadratic)
        if let Some(last) = result.last_mut()
            && c.index < last.end
        {
            if c.kind.prio() > last.kind.prio() {
                *last = c;
            }
            continue;
        }
        result.push(c);
    }
    result
}

// ---------------------------------------------------------------------------------------------- scoring

const MONTHS: &[&str] = &[
    "jan", "feb", "mär", "mar", "apr", "mai", "may", "jun", "jul", "aug", "sep", "okt", "oct",
    "nov", "dez", "dec",
];

/// `[©]|copyright|\d{1,2}\.\s?\d{1,2}\.|\b(jan|feb|mär|...)` (case-insensitive) anywhere in `s`.
fn date_context(s: &[u16]) -> bool {
    let dot = u16::from(b'.');
    // \d{1,2}\. starting at i: the positions right after the dot (at most two)
    let num_dot = |i: usize| -> [Option<usize>; 2] {
        let digit = s.get(i).is_some_and(|&u| is_digit(u));
        let one = digit && s.get(i + 1) == Some(&dot);
        let two = digit && s.get(i + 1).is_some_and(|&u| is_digit(u)) && s.get(i + 2) == Some(&dot);
        [one.then_some(i + 2), two.then_some(i + 3)]
    };
    let has_num_dot = |i: usize| num_dot(i).iter().any(Option::is_some);
    let months = month_units();
    for i in 0..s.len() {
        let u = s[i];
        if u == 0xa9 || starts_with_ascii_ci(s, i, "copyright") {
            return true;
        }
        for j in num_dot(i).into_iter().flatten() {
            if has_num_dot(j) || (s.get(j).is_some_and(|&v| is_space(v)) && has_num_dot(j + 1)) {
                return true;
            }
        }
        if i == 0 || !is_word(s[i - 1]) {
            for m in months {
                if i + m.len() <= s.len()
                    && m.iter().enumerate().all(|(k, &c)| canon(s[i + k]) == c)
                {
                    return true;
                }
            }
        }
    }
    false
}

/// [`MONTHS`] as canonicalised UTF-16.
fn month_units() -> &'static [Vec<u16>] {
    static UNITS: OnceLock<Vec<Vec<u16>>> = OnceLock::new();
    UNITS.get_or_init(|| {
        MONTHS
            .iter()
            .map(|m| m.encode_utf16().map(canon).collect())
            .collect()
    })
}

fn looks_like_year(code: &[u16], t: &[u16], index: usize, current_year: i32) -> bool {
    // ^(19|20)\d{2}$
    if code.len() != 4
        || !code.iter().all(|&u| is_digit(u))
        || !(code[..2] == [0x31, 0x39] || code[..2] == [0x32, 0x30])
    {
        return false;
    }
    let around = &t[index.saturating_sub(12)..(index + code.len() + 12).min(t.len())];
    if date_context(around) {
        return true;
    }
    let y: i32 = code
        .iter()
        .fold(0, |acc, &u| acc * 10 + i32::from(u - 0x30));
    (y - current_year).abs() <= 1 // the current year (e.g. in a footer) is almost never a code
}

/// True when only whitespace (as `String.prototype.trim` sees it) stands between the candidate and the line breaks
/// around it, i.e. the trimmed line is the candidate itself. Stops at the first other character, so a long line
/// costs nothing.
fn alone_on_line(t: &[u16], start: usize, end: usize) -> bool {
    t[..start]
        .iter()
        .rev()
        .take_while(|&&u| u != NL)
        .all(|&u| is_space(u))
        && t[end..]
            .iter()
            .take_while(|&&u| u != NL)
            .all(|&u| is_space(u))
}

const NEGATIVE_WORDS: &[&str] = &[
    "bestell",
    "order",
    "rechnung",
    "invoice",
    "kunden",
    "customer",
    "tracking",
    "sendung",
    "konto",
    "iban",
    "betrag",
    "amount",
    "summe",
    "total",
    "tel",
    "phone",
    "telefon",
    "hotline",
    "plz",
    "postleitzahl",
    "ticket",
    "referenz",
    "reference",
    "ref",
    "artikel",
    "item",
];

/// Words that rather point to order, invoice or customer numbers:
/// `(bestell|order|...|account\s*(no|nr|number)|...|tel\.?|...|ref\.?|artikel|item)` (case-insensitive).
fn negative_context(s: &[u16]) -> bool {
    (0..s.len())
        .filter(|&i| s[i] < 128 && (s[i] as u8).is_ascii_alphabetic())
        .any(|i| {
            let first = (s[i] as u8).to_ascii_lowercase();
            NEGATIVE_WORDS
                .iter()
                .any(|w| w.as_bytes()[0] == first && starts_with_ascii_ci(s, i, w))
                || {
                    starts_with_ascii_ci(s, i, "account") && {
                        let j = i + 7 + s[i + 7..].iter().take_while(|&&u| is_space(u)).count();
                        starts_with_ascii_ci(s, j, "no")
                            || starts_with_ascii_ci(s, j, "nr")
                            || starts_with_ascii_ci(s, j, "number")
                    }
                }
        })
}

/// Looks like a phone number ("+49 ...", "+1 (415) 555-0132"): `[+]\s?\d*\s*$` or `[+]\d[\d\s()./-]*$`.
fn phone_before(s: &[u16]) -> bool {
    let plus = u16::from(b'+');
    // \d*\s*$ from k
    let digits_then_space = |k: usize| {
        s[k..]
            .iter()
            .skip_while(|&&u| is_digit(u))
            .all(|&u| is_space(u))
    };
    s.iter()
        .enumerate()
        .filter(|&(_, &u)| u == plus)
        .any(|(i, _)| {
            let j = i + 1;
            let first = digits_then_space(j)
                || (s.get(j).is_some_and(|&u| is_space(u)) && digits_then_space(j + 1));
            let groups = s.get(j).is_some_and(|&u| is_digit(u))
                && s[j + 1..].iter().all(|&u| {
                    is_digit(u) || is_space(u) || matches!(u, 0x28 | 0x29 | 0x2e | 0x2f | 0x2d)
                });
            first || groups
        })
}

fn score_candidate(c: &Cand, t: &[u16], keywords: &[(usize, usize)], current_year: i32) -> f64 {
    let mut score = 0.0;
    let len = c.code.len();

    // Length: 6 is the most common
    score += match len {
        6 => 3.0,
        4 | 5 | 7 | 8 => 1.5,
        _ => 0.5,
    };

    if c.kind == Kind::Prefixed {
        score += 3.0;
    }
    if c.kind == Kind::Alnum {
        score -= 1.5; // alphanumeric only with strong context
    }
    if c.kind == Kind::Digits && looks_like_year(&c.code, t, c.index, current_year) {
        score -= 3.0;
    }
    if len >= 2 && is_digit(c.code[0]) && c.code.iter().all(|&u| u == c.code[0]) {
        score -= 2.0; // 000000 / 111111
    }

    // Is the code alone on its line?
    if alone_on_line(t, c.index, c.end) {
        score += 3.0;
    }

    // Distance to keywords. keywords are sorted and never overlap, so only two can be nearest: the last one
    // ending at or before the candidate and the one after it
    let lo = keywords.partition_point(|&(_, end)| end <= c.index);
    let mut best = f64::INFINITY;
    if lo > 0 {
        best = (c.index - keywords[lo - 1].1) as f64; // keyword before it (typical: "Code: 123456")
    }
    if let Some(&(k_index, _)) = keywords.get(lo) {
        // after it ("123456 ist dein Code"), otherwise it overlaps the candidate
        let dist = if c.end <= k_index {
            (k_index - c.end) as f64 * 1.5
        } else {
            0.0
        };
        if dist < best {
            best = dist;
        }
    }
    if best <= 5.0 {
        score += 6.0;
    } else if best <= 25.0 {
        score += 4.5;
    } else if best <= 80.0 {
        score += 3.0;
    } else if best <= 200.0 {
        score += 1.0;
    } else if !keywords.is_empty() {
        score -= 1.0;
    }

    // Negative context right before it
    let before = &t[c.index.saturating_sub(30)..c.index];
    if negative_context(before) {
        score -= 5.0;
    }
    // Looks like a phone number (+49 ...); international numbers with several groups ("+49 30 1234567",
    // "+1 (415) 555-0132") count as phone numbers too
    if phone_before(before) {
        score -= 5.0;
    }

    score
}

#[cfg(test)]
mod tests {
    use super::*;

    const YEAR: i32 = 2026;

    fn code(text: &str) -> Option<String> {
        extract_code_for_year(text, YEAR).map(|f| f.code)
    }

    #[test]
    fn year_of_epoch() {
        assert_eq!(year_of(0), 1970);
        assert_eq!(year_of(1_800_000_000_000), 2027);
        assert_eq!(year_of(1_798_761_599_999), 2026); // 2026-12-31T23:59:59.999Z
        assert_eq!(year_of(1_798_761_600_000), 2027);
        assert_eq!(year_of(-1), 1969);
    }

    #[test]
    fn normalize_like_javascript() {
        assert_eq!(
            normalize("  a\r\nb\rc \t\t d\u{200b} \u{200b} e\u{feff}  "),
            "a\nb\nc d e"
        );
        assert_eq!(normalize("x\u{a0}\u{a0}y"), "x\u{a0}\u{a0}y");
        assert_eq!(normalize("\t"), "");
    }

    #[test]
    fn international_phone_number_is_not_a_code() {
        assert_eq!(code("To verify, call +49 30 1234567."), None);
        assert_eq!(
            code("Your security code is 482913. If this was not you, call +49 30 1234567.")
                .as_deref(),
            Some("482913")
        );
    }

    #[test]
    fn keyword_alternation_takes_the_first_listed_keyword() {
        let t: Vec<u16> = "pincode".encode_utf16().collect();
        let ct: Vec<u16> = t.iter().map(|&u| canon(u)).collect();
        assert_eq!(keyword_positions(&t, &ct), vec![(0, 3), (3, 7)]); // "pin", then "code"
        let t: Vec<u16> = "Sign   In Code".encode_utf16().collect();
        let ct: Vec<u16> = t.iter().map(|&u| canon(u)).collect();
        assert_eq!(keyword_positions(&t, &ct), vec![(0, 14)]);
    }

    #[test]
    fn webotp_line() {
        let f = extract_code_for_year("Code 112233\n\n@login.example.co.uk #112233", YEAR).unwrap();
        assert_eq!(f.kind, Kind::WebOtp);
        assert_eq!(f.origin_domain.as_deref(), Some("login.example.co.uk"));
        assert_eq!(f.confidence, 1.0);
        let f = extract_code_for_year("@Example.COM #AB-12 @other.example.org  ", YEAR).unwrap();
        assert_eq!(
            (f.code.as_str(), f.origin_domain.as_deref()),
            ("AB-12", Some("example.com"))
        );
        assert!(
            extract_code_for_year("@example.c0m #123456", YEAR)
                .is_none_or(|f| f.kind != Kind::WebOtp)
        );
        assert!(extract_code_for_year("@example.com #12", YEAR).is_none());
    }

    #[test]
    fn year_and_amounts() {
        assert_eq!(code("Your code 2026 expires"), None);
        assert_eq!(code("Your code 4711 expires").as_deref(), Some("4711"));
        assert_eq!(code("Code 1234 EUR"), None);
        assert_eq!(code("Code 1234 h"), None);
        assert_eq!(code("Code 1234 hours").as_deref(), Some("1234"));
    }

    #[test]
    fn json_shape() {
        let f = extract_code_for_year("G-482913 ist dein Google-Bestätigungscode.", YEAR).unwrap();
        assert_eq!(
            serde_json::to_string(&f).unwrap(),
            r#"{"code":"482913","confidence":0.75,"kind":"prefixed"}"#
        );
    }
}
