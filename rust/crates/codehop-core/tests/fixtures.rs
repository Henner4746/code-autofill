//! The shared fixtures of `companion/test/fixtures/`: the contract between codehop-core and the JavaScript and
//! Kotlin implementations it replaces. Every case must give exactly the expected result.

use std::collections::HashSet;

use codehop_core::extract::{Kind, extract_code_for_year, year_of};
use codehop_core::mailauth::sender_verified;
use codehop_core::pairing::{check, is_pairing_url};
use serde::Deserialize;

#[derive(Deserialize)]
struct ExtractCase {
    id: String,
    text: String,
    expected: Option<String>,
    #[serde(rename = "originDomain")]
    origin_domain: Option<String>,
    tags: Vec<String>,
}

#[derive(Deserialize)]
struct Cases<T> {
    cases: Vec<T>,
}

fn extract_cases() -> Vec<ExtractCase> {
    let text = include_str!("../../../../companion/test/fixtures/extract-cases.json");
    serde_json::from_str::<Cases<ExtractCase>>(text)
        .unwrap()
        .cases
}

/// The current year, as the JavaScript test reads it (the extractor itself takes it as a parameter).
fn this_year() -> i32 {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    year_of(ms)
}

#[test]
fn extract_fixture_has_enough_cases_of_every_kind() {
    let cases = extract_cases();
    assert!(cases.len() >= 25, "only {} cases", cases.len());
    for tag in ["de", "en", "webotp", "finance", "tan", "false-positive"] {
        assert!(
            cases.iter().any(|c| c.tags.iter().any(|t| t == tag)),
            "no \"{tag}\" case"
        );
    }
    let ids: HashSet<&str> = cases.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids.len(), cases.len(), "duplicate case id");
}

#[test]
fn extract_fixture_every_case() {
    let cases = extract_cases();
    // The fixture's footers say "© 2026"; the cases must not depend on the year they are run in
    for year in [this_year(), 2026, 2030] {
        let failures: Vec<String> = cases
            .iter()
            .filter_map(|c| {
                let r = extract_code_for_year(&c.text, year);
                let code = r.as_ref().map(|f| f.code.clone());
                if code != c.expected {
                    return Some(format!(
                        "{}: expected {:?}, got {:?}",
                        c.id, c.expected, code
                    ));
                }
                let origin = r.as_ref().and_then(|f| f.origin_domain.clone());
                if r.is_some() && origin != c.origin_domain {
                    return Some(format!(
                        "{}: origin expected {:?}, got {:?}",
                        c.id, c.origin_domain, origin
                    ));
                }
                if r.as_ref()
                    .is_some_and(|f| (f.kind == Kind::WebOtp) != c.origin_domain.is_some())
                {
                    return Some(format!("{}: WebOTP kind and origin disagree", c.id));
                }
                None
            })
            .collect();
        assert!(
            failures.is_empty(),
            "{} of {} cases differ ({year}):\n{}",
            failures.len(),
            cases.len(),
            failures.join("\n")
        );
    }
}

#[derive(Deserialize)]
struct AuthCase {
    id: String,
    #[serde(rename = "authResults")]
    auth_results: Vec<String>,
    #[serde(rename = "fromDomain")]
    from_domain: Option<String>,
    expected: bool,
}

#[test]
fn mailauth_fixture_every_case() {
    let text = include_str!("../../../../companion/test/fixtures/mailauth-cases.json");
    let cases = serde_json::from_str::<Cases<AuthCase>>(text).unwrap().cases;
    let ids: Vec<&str> = cases.iter().map(|c| c.id.as_str()).collect();
    for id in [
        "dmarc-fail",
        "dmarc-none",
        "gmail-dmarc-pass",
        "dkim-pass-unaligned-third-party",
        "spoofed-header-added-by-sender",
    ] {
        assert!(ids.contains(&id), "missing case {id}");
    }
    assert!(
        cases.iter().any(|c| c.auth_results.len() > 1),
        "no case with several headers"
    );
    assert_eq!(
        ids.iter().collect::<HashSet<_>>().len(),
        ids.len(),
        "duplicate case id"
    );
    let failures: Vec<String> = cases
        .iter()
        .filter(|c| sender_verified(&c.auth_results, c.from_domain.as_deref()) != c.expected)
        .map(|c| format!("{}: expected {}", c.id, c.expected))
        .collect();
    assert!(
        failures.is_empty(),
        "{} of {} cases differ:\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}

#[derive(Deserialize)]
struct HostCase {
    url: String,
    note: String,
}

#[derive(Deserialize)]
struct Hosts {
    allow: Vec<HostCase>,
    deny: Vec<HostCase>,
}

#[test]
fn pairing_fixture_every_case() {
    let text = include_str!("../../../../companion/test/fixtures/pairing-hosts.json");
    let hosts: Hosts = serde_json::from_str(text).unwrap();
    assert!(hosts.allow.len() >= 10 && hosts.deny.len() >= 30);
    let token = "abcdefghijklmnop0123";
    for c in &hosts.allow {
        assert!(is_pairing_url(&c.url), "allow: {} ({})", c.url, c.note);
        assert!(
            matches!(
                check(&c.url, token),
                codehop_core::pairing::Check::Ok { .. }
            ),
            "allow: {}",
            c.url
        );
    }
    for c in &hosts.deny {
        assert!(!is_pairing_url(&c.url), "deny: {:?} ({})", c.url, c.note);
        assert!(
            matches!(
                check(&c.url, token),
                codehop_core::pairing::Check::Rejected { .. }
            ),
            "deny: {:?}",
            c.url
        );
    }
}
