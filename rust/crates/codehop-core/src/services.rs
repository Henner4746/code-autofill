//! The service list: service -> login domains, mail domains, SMS sender names and keywords. Used for two things:
//!  - matching SMS senders ("Microsoft", "Google", ...) and mail sender domains to a service
//!  - deciding on which websites a code may be filled in and submitted automatically
//!
//! Every entry in `domains` is a registrable domain (eTLD+1), never a subdomain. The built-in list is
//! `companion/src/services.json`, embedded at build time; a `services.local.json` the user keeps next to the
//! companion is merged in front of it at run time ([`Services::with_local`]).
//!
//! Port of `companion/src/services.js`. Behaviour kept from it where the other ports differed:
//! - `byDomain` climbs from the most specific listed entry up to the registrable domain ("signin.aws.amazon.com"
//!   -> AWS, not Amazon); the extension's `pipeline.js` only looked at the registrable domain.
//! - Entries are lower-cased (domains, mail domains, SMS senders, keywords), as in the companion and `Services.kt`.
//! - `noAuto` in an entry wins over the built-in finance list (all three). An entry's `finance` field, which only
//!   `Services.kt` read, is honoured as well when `noAuto` is absent: it can only make a service stricter.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Source;
use crate::js;
pub use crate::origin::registrable;

const BUILTIN_JSON: &str = include_str!("../../../../companion/src/services.json");

/// Banks and payment services: their codes often confirm transfers, so they are never submitted automatically.
pub const FINANCE: &[&str] = &[
    "paypal",
    "sparkasse",
    "vrbank",
    "ing",
    "dkb",
    "comdirect",
    "commerzbank",
    "deutschebank",
    "n26",
    "revolut",
    "trade-republic",
    "klarna",
    "binance",
    "coinbase",
    "stripe",
];

/// Senders at bulk mail services and free mail providers say nothing about the website.
pub const GENERIC_MAILERS: &[&str] = &[
    "gmail.com",
    "googlemail.com",
    "outlook.com",
    "hotmail.com",
    "live.com",
    "yahoo.com",
    "gmx.de",
    "gmx.net",
    "web.de",
    "icloud.com",
    "sendgrid.net",
    "amazonses.com",
    "mailgun.org",
    "mandrillapp.com",
    "sparkpostmail.com",
    "mailchimp.com",
    "mcsv.net",
    "postmarkapp.com",
    "sendinblue.com",
    "brevo.com",
    "mailjet.com",
    "zendesk.com",
    "freshdesk.com",
];

/// `None` (no sender domain) or a free mail / bulk mail domain.
pub fn is_generic_mailer(domain: Option<&str>) -> bool {
    domain.is_none_or(|d| d.is_empty() || GENERIC_MAILERS.contains(&d))
}

/// One service, prepared for lookups.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Service {
    pub id: String,
    pub name: String,
    /// Sites the user signs in on (registrable domains), lower case.
    pub domains: Vec<String>,
    /// Domains the service sends mail from, lower case.
    pub mail_domains: Vec<String>,
    /// SMS sender names, lower case; names two services share are removed.
    pub sms_senders: Vec<String>,
    /// Words that name the service in a text, lower case.
    pub keywords: Vec<String>,
    /// Bank or payment service: its codes are never used without a click.
    pub no_auto: bool,
}

/// What loading `services.local.json` gave.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LocalReport {
    /// Entries merged in.
    pub loaded: usize,
    /// Entries left out because the lookup cannot use them (no id or name, a list field that is not a list of
    /// strings). The companion warns with this count.
    pub skipped: usize,
    /// Why the whole file was ignored (not JSON, not an array). The companion warns with this message.
    pub error: Option<String>,
}

const LIST_FIELDS: &[&str] = &["domains", "mailDomains", "smsSenders", "keywords"];

/// Can the lookup use this `services.local.json` entry? An object with a non-empty string `id` and `name`, and
/// every list field absent or a list of strings.
pub fn is_valid_entry(v: &Value) -> bool {
    let Some(o) = v.as_object() else { return false };
    let non_empty = |k: &str| {
        o.get(k)
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty())
    };
    non_empty("id")
        && non_empty("name")
        && LIST_FIELDS.iter().all(|f| match o.get(*f) {
            None => true,
            Some(Value::Array(a)) => a.iter().all(Value::is_string),
            Some(_) => false,
        })
}

/// Parses `services.local.json`: the usable entries and the number of entries left out, or why the file as a whole
/// cannot be used (broken JSON, or a single object instead of an array, which used to crash the companion).
pub fn parse_local(json: &str) -> Result<(Vec<Value>, usize), String> {
    let v: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let Value::Array(list) = v else {
        return Err("expected a JSON array".to_string());
    };
    let total = list.len();
    let valid: Vec<Value> = list.into_iter().filter(is_valid_entry).collect();
    let skipped = total - valid.len();
    Ok((valid, skipped))
}

/// JavaScript truthiness of a JSON value.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

fn lower_list(v: Option<&Value>) -> Option<Vec<String>> {
    match v {
        Some(Value::Array(a)) => Some(
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_lowercase)
                .collect(),
        ),
        _ => None,
    }
}

fn prepare(entry: &Value) -> Option<Service> {
    let o = entry.as_object()?;
    let id = o.get("id")?.as_str()?.to_string();
    let name = o
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(&id)
        .to_string();
    let no_auto = match (o.get("noAuto"), o.get("finance")) {
        (Some(v), _) if !v.is_null() => truthy(v),
        (_, Some(v)) if !v.is_null() => truthy(v),
        _ => FINANCE.contains(&id.as_str()),
    };
    Some(Service {
        domains: lower_list(o.get("domains")).unwrap_or_default(),
        mail_domains: lower_list(o.get("mailDomains")).unwrap_or_default(),
        sms_senders: lower_list(o.get("smsSenders")).unwrap_or_else(|| vec![name.to_lowercase()]),
        keywords: lower_list(o.get("keywords")).unwrap_or_else(|| vec![name.to_lowercase()]),
        id,
        name,
        no_auto,
    })
}

/// An SMS sender name reduced to `[a-z0-9]`.
fn alnum(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        .collect()
}

/// The prepared service list with its lookup tables.
#[derive(Clone, Debug)]
pub struct Services {
    all: Vec<Service>,
    /// listed domain or mail domain -> first service that lists it
    domain_owner: HashMap<String, usize>,
    /// per service, same order as `all`: its SMS sender names reduced to [a-z0-9]
    sender_keys: Vec<Vec<String>>,
    /// reduced SMS sender name -> first service that has it
    sender_owner: HashMap<String, usize>,
    /// per service: keywords as UTF-16, canonicalised for case-insensitive matching
    keyword_units: Vec<Vec<Vec<u16>>>,
}

/// Where a code belongs: the service (if known) and the login domains it may be used on.
#[derive(Clone, Debug, PartialEq)]
pub struct Origin<'a> {
    pub service: Option<&'a Service>,
    pub domains: Vec<String>,
}

fn unique(list: impl IntoIterator<Item = Option<String>>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for d in list.into_iter().flatten() {
        if !d.is_empty() && !out.contains(&d) {
            out.push(d);
        }
    }
    out
}

impl Services {
    /// The built-in list (`companion/src/services.json`).
    pub fn builtin() -> Services {
        Services::from_entries(&[])
    }

    /// The built-in list, prepared once per process.
    pub fn shared() -> &'static Services {
        static SHARED: OnceLock<Services> = OnceLock::new();
        SHARED.get_or_init(Services::builtin)
    }

    /// The built-in list with the entries of `services.local.json` (its text) in front of it. A file that cannot
    /// be used is ignored; the report says what happened, for the companion's warning.
    pub fn with_local(local_json: &str) -> (Services, LocalReport) {
        match parse_local(local_json) {
            Ok((entries, skipped)) => {
                let report = LocalReport {
                    loaded: entries.len(),
                    skipped,
                    error: None,
                };
                (Services::from_entries(&entries), report)
            }
            Err(e) => (
                Services::builtin(),
                LocalReport {
                    error: Some(e),
                    ..LocalReport::default()
                },
            ),
        }
    }

    /// `local` entries (already validated, see [`parse_local`]) followed by the built-in list.
    pub fn from_entries(local: &[Value]) -> Services {
        let builtin: Vec<Value> = serde_json::from_str(BUILTIN_JSON).unwrap_or_default();
        let mut all: Vec<Service> = local
            .iter()
            .chain(builtin.iter())
            .filter_map(prepare)
            .collect();

        // Ambiguous SMS senders (the same name for two services) are ignored instead of guessed
        let mut owners: HashMap<String, Option<String>> = HashMap::new();
        for s in &all {
            for x in &s.sms_senders {
                let k = alnum(x);
                let v = match owners.get(&k) {
                    Some(prev) if prev.as_deref() != Some(s.id.as_str()) => None,
                    _ => Some(s.id.clone()),
                };
                owners.insert(k, v);
            }
        }
        for s in &mut all {
            let id = s.id.clone();
            s.sms_senders.retain(|x| {
                owners
                    .get(&alnum(x))
                    .is_some_and(|o| o.as_deref() == Some(id.as_str()))
            });
        }

        // Lookup tables built once instead of per message. Each keeps the first service in list order.
        let mut domain_owner = HashMap::new();
        for (i, s) in all.iter().enumerate() {
            for d in s.domains.iter().chain(&s.mail_domains) {
                domain_owner.entry(d.clone()).or_insert(i);
            }
        }
        let sender_keys: Vec<Vec<String>> = all
            .iter()
            .map(|s| s.sms_senders.iter().map(|x| alnum(x)).collect())
            .collect();
        let mut sender_owner = HashMap::new();
        for (i, keys) in sender_keys.iter().enumerate() {
            for k in keys {
                sender_owner.entry(k.clone()).or_insert(i);
            }
        }
        let keyword_units = all
            .iter()
            .map(|s| {
                s.keywords
                    .iter()
                    .map(|k| k.encode_utf16().map(js::canon).collect())
                    .collect()
            })
            .collect();
        Services {
            all,
            domain_owner,
            sender_keys,
            sender_owner,
            keyword_units,
        }
    }

    /// All services, local entries first.
    pub fn all(&self) -> &[Service] {
        &self.all
    }

    pub fn by_id(&self, id: &str) -> Option<&Service> {
        if id.is_empty() {
            return None;
        }
        self.all.iter().find(|s| s.id == id)
    }

    /// Service for a host or domain. The most specific listed entry wins ("signin.aws.amazon.com" -> AWS, not
    /// Amazon), but the search never climbs above the registrable domain, so "co.uk" or "evil.io" can never pick a
    /// service.
    pub fn by_domain(&self, domain: &str) -> Option<&Service> {
        let d = registrable(domain)?;
        let host = domain.to_lowercase();
        let host = host.trim_matches('.');
        let labels: Vec<&str> = match host.strip_suffix(&format!(".{d}")) {
            Some(sub) => sub.split('.').collect(),
            None => Vec::new(),
        };
        for i in 0..=labels.len() {
            let mut candidate = labels[i..].join(".");
            if i < labels.len() {
                candidate.push('.');
            }
            candidate.push_str(&d);
            if let Some(&idx) = self.domain_owner.get(&candidate) {
                return Some(&self.all[idx]);
            }
        }
        None
    }

    /// Service for an SMS sender name. Numbers and short codes do not reveal the service.
    pub fn by_sms_sender(&self, sender: &str) -> Option<&Service> {
        let s = alnum(&js::trim(sender).to_lowercase());
        if s.is_empty() || s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        if let Some(&i) = self.sender_owner.get(&s) {
            return Some(&self.all[i]);
        }
        self.sender_keys
            .iter()
            .position(|keys| {
                keys.iter().any(|n| {
                    n.len() >= 4
                        && (s.starts_with(n.as_str())
                            || (n.starts_with(s.as_str()) && s.len() >= 4))
                })
            })
            .map(|i| &self.all[i])
    }

    /// Looks for a service name in the text ("G-123456 ist dein Google-Bestätigungscode"): a keyword with no
    /// letter or digit right before or after it; the earliest match wins, on a tie the first service.
    pub fn by_text(&self, text: &str) -> Option<&Service> {
        let t: Vec<u16> = text.to_lowercase().encode_utf16().collect();
        let ct: Vec<u16> = t.iter().map(|&u| js::canon(u)).collect();
        let mut best: Option<(usize, usize)> = None;
        for (i, keywords) in self.keyword_units.iter().enumerate() {
            for k in keywords {
                if let Some(idx) = keyword_index(&ct, k)
                    && best.is_none_or(|(b, _)| idx < b)
                {
                    best = Some((idx, i));
                }
            }
        }
        best.map(|(_, i)| &self.all[i])
    }

    /// Where a code from this message belongs. The mail display name is ignored on purpose: anyone can set it,
    /// so it must not pick a service.
    pub fn resolve_origin(
        &self,
        source: Source,
        from: &str,
        text: &str,
        origin_domain: Option<&str>,
    ) -> Origin<'_> {
        // 1) An origin-bound code (WebOTP format) is the most reliable
        if let Some(od) = origin_domain.filter(|d| !d.is_empty()) {
            let d = registrable(od);
            let svc = d.as_deref().and_then(|d| self.by_domain(d));
            let domains = unique(
                std::iter::once(d)
                    .chain(svc.iter().flat_map(|s| s.domains.iter().cloned().map(Some))),
            );
            return Origin {
                service: svc,
                domains,
            };
        }

        if source == Source::Sms {
            let svc = self.by_sms_sender(from).or_else(|| self.by_text(text));
            return Origin {
                service: svc,
                domains: svc.map(|s| s.domains.clone()).unwrap_or_default(),
            };
        }

        // Mail: sender domain
        let addr = from.to_lowercase();
        let from_host = addr.rsplit('@').next().unwrap_or(&addr);
        let from_domain = registrable(from_host);
        // Senders at free mail providers (someone@gmail.com) say nothing about the website
        if is_generic_mailer(from_domain.as_deref()) {
            return Origin {
                service: None,
                domains: Vec::new(),
            };
        }
        if let Some(svc) = self.by_domain(from_host) {
            let domains = unique(
                svc.domains
                    .iter()
                    .cloned()
                    .map(Some)
                    .chain(std::iter::once(from_domain)),
            );
            return Origin {
                service: Some(svc),
                domains,
            };
        }
        // Unknown sender: the sender domain itself counts as the login domain (e.g. bank.de -> login.bank.de).
        // For mail the text is deliberately NOT used for domains: only the real sender domain counts.
        Origin {
            service: None,
            domains: unique([from_domain]),
        }
    }
}

/// `(^|[^a-z0-9])keyword([^a-z0-9]|$)` (case-insensitive) on canonicalised units: index of the first match
/// (the position of the character before the keyword, or 0 at the start).
fn keyword_index(ct: &[u16], k: &[u16]) -> Option<usize> {
    if k.is_empty() {
        return None;
    }
    let alnum = |u: u16| u < 128 && (u as u8).is_ascii_alphanumeric();
    let at = |q: usize| {
        q + k.len() <= ct.len()
            && ct[q..q + k.len()] == *k
            && ct.get(q + k.len()).is_none_or(|&u| !alnum(u))
    };
    (0..ct.len()).find(|&p| (p == 0 && at(0)) || (!alnum(ct[p]) && at(p + 1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s() -> &'static Services {
        Services::shared()
    }
    fn id(svc: Option<&Service>) -> Option<&str> {
        svc.map(|s| s.id.as_str())
    }

    #[test]
    fn subdomains_match_their_service() {
        assert_eq!(id(s().by_domain("paypal.com")), Some("paypal"));
        assert_eq!(id(s().by_domain("www.paypal.com")), Some("paypal"));
        assert_eq!(id(s().by_domain("accounts.google.com")), Some("google"));
        assert_eq!(id(s().by_domain("login.live.com")), Some("microsoft"));
        assert_eq!(id(s().by_domain("a.b.c.github.com")), Some("github"));
        assert_eq!(id(s().by_domain("PayPal.COM.")), Some("paypal"));
        assert_eq!(
            id(s().by_domain("accountprotection.microsoft.com")),
            Some("microsoft")
        );
        assert_eq!(id(s().by_domain("verify.signin.aws")), Some("aws"));
    }

    #[test]
    fn the_most_specific_listed_entry_wins() {
        assert_eq!(id(s().by_domain("aws.amazon.com")), Some("aws"));
        assert_eq!(id(s().by_domain("signin.aws.amazon.com")), Some("aws"));
        assert_eq!(id(s().by_domain("www.amazon.com")), Some("amazon"));
    }

    #[test]
    fn lookalike_domains_are_rejected() {
        for host in [
            "evilpaypal.com",
            "paypal.com.evil.io",
            "login.paypal.com.evil.io",
            "paypal-login.com",
            "paypa1.com",
            "paypal.github.io",
            "xn--pypal-4ve.com",
            "google.com.co",
            "microsoft.com-login.net",
        ] {
            assert_eq!(s().by_domain(host), None, "{host}");
        }
    }

    #[test]
    fn registrable_domain_handles_multi_part_suffixes() {
        assert_eq!(
            registrable("login.example.co.uk").as_deref(),
            Some("example.co.uk")
        );
        assert_eq!(
            registrable("example.co.uk").as_deref(),
            Some("example.co.uk")
        );
        assert_eq!(
            registrable("www.amazon.co.uk").as_deref(),
            Some("amazon.co.uk")
        );
        assert_eq!(registrable("foo.bar.com.au").as_deref(), Some("bar.com.au"));
        assert_eq!(registrable("co.uk"), None);
        assert_eq!(
            registrable("user.github.io").as_deref(),
            Some("user.github.io")
        );
        assert_eq!(registrable(""), None);
        assert_eq!(id(s().by_domain("www.amazon.co.uk")), Some("amazon"));
        assert_eq!(s().by_domain("co.uk"), None);
    }

    #[test]
    fn webotp_origin_binds_the_code_to_the_real_domain() {
        let o = s().resolve_origin(Source::Sms, "", "", Some("paypal.com.evil.io"));
        assert_eq!((o.service, o.domains), (None, vec!["evil.io".to_string()]));
        let real = s().resolve_origin(Source::Sms, "", "", Some("www.paypal.com"));
        assert_eq!(id(real.service), Some("paypal"));
        assert_eq!(real.domains[0], "paypal.com");
        assert_eq!(
            s().resolve_origin(Source::Sms, "", "", Some("login.example.co.uk"))
                .domains,
            ["example.co.uk"]
        );
        assert_eq!(
            s().resolve_origin(
                Source::Sms,
                "+4915112345678",
                "Code 112233",
                Some("login.example.co.uk")
            )
            .domains[0],
            "example.co.uk"
        );
    }

    #[test]
    fn mail_from_a_lookalike_sender_does_not_get_the_real_service() {
        let o = s().resolve_origin(Source::Gmail, "service@paypal.com.evil.io", "", None);
        assert_eq!(o.service, None);
        assert_eq!(o.domains, ["evil.io"]);
        assert_eq!(
            id(s()
                .resolve_origin(Source::Gmail, "service@mail.paypal.de", "", None)
                .service),
            Some("paypal")
        );
    }

    #[test]
    fn origin_of_sms_and_mail() {
        let o = s().resolve_origin(Source::Sms, "Microsoft", "Code 1234", None);
        assert_eq!(id(o.service), Some("microsoft"));
        assert!(o.domains.contains(&"live.com".to_string()));
        let o = s().resolve_origin(
            Source::Sms,
            "+4915112345678",
            "G-123456 ist dein Google-Bestätigungscode",
            None,
        );
        assert_eq!(id(o.service), Some("google"));
        let o = s().resolve_origin(
            Source::Outlook,
            "account-security-noreply@accountprotection.microsoft.com",
            "",
            None,
        );
        assert_eq!(id(o.service), Some("microsoft"));
        assert!(o.domains.contains(&"microsoftonline.com".to_string()));
        assert_eq!(
            s().resolve_origin(Source::Gmail, "noreply@login.meinebank.de", "", None)
                .domains,
            ["meinebank.de"]
        );
        assert!(
            s().resolve_origin(Source::Gmail, "irgendwer@gmail.com", "", None)
                .domains
                .is_empty()
        );
        assert!(
            s().resolve_origin(Source::Gmail, "", "", None)
                .domains
                .is_empty()
        );
    }

    #[test]
    fn sms_sender_lookalikes_and_phone_numbers_give_no_service() {
        assert_eq!(id(s().by_sms_sender("PayPal")), Some("paypal"));
        assert_eq!(s().by_sms_sender("PayPaI"), None);
        assert_eq!(s().by_sms_sender("+4915112345678"), None);
        assert_eq!(s().by_sms_sender("82345"), None);
        assert_eq!(s().by_sms_sender("  "), None);
        assert_eq!(id(s().by_sms_sender(" microsoft ")), Some("microsoft"));
    }

    #[test]
    fn by_text_takes_the_earliest_keyword_with_boundaries() {
        assert_eq!(
            id(s().by_text("G-123456 ist dein Google-Bestätigungscode")),
            Some("google")
        );
        assert_eq!(
            id(s().by_text("Your Microsoft or Google code")),
            Some("microsoft")
        );
        assert_eq!(s().by_text("googleplex 123"), None);
        assert_eq!(s().by_text(""), None);
    }

    #[test]
    fn login_domains_are_registrable_and_belong_to_one_service_only() {
        let mut owner: HashMap<&str, &str> = HashMap::new();
        for svc in s().all() {
            for d in &svc.domains {
                // withgoogle.com is itself a private public suffix (each subdomain is its own site)
                if d != "withgoogle.com" {
                    assert!(registrable(d).is_some(), "{}: {d} is not a domain", svc.id);
                }
                assert!(
                    owner.get(d.as_str()).is_none_or(|o| *o == svc.id),
                    "{d} listed twice"
                );
                owner.insert(d, &svc.id);
            }
        }
        assert!(s().by_id("paypal").unwrap().no_auto);
        assert!(!s().by_id("github").unwrap().no_auto);
        assert_eq!(s().by_id(""), None);
    }

    #[test]
    fn local_entries_are_validated_and_come_first() {
        let list = r#"[{"id":"example","name":"Example","domains":["Example.com"]}]"#;
        let (svc, report) = Services::with_local(list);
        assert_eq!(
            report,
            LocalReport {
                loaded: 1,
                skipped: 0,
                error: None
            }
        );
        assert_eq!(svc.all()[0].id, "example");
        assert_eq!(svc.all()[0].domains, ["example.com"]);
        assert_eq!(svc.all()[0].sms_senders, ["example"]);
        assert_eq!(id(svc.by_domain("login.example.com")), Some("example"));

        let (_, broken) = Services::with_local("{ nope");
        assert!(broken.error.is_some());
        let (_, object) = Services::with_local(r#"{"id":"example","name":"Example"}"#);
        assert_eq!(object.error.as_deref(), Some("expected a JSON array"));

        let mixed = r#"[null, {"id":"x","domains":["x.com"]}, {"id":"y","name":"Y","domains":"y.com"},
            {"id":"z","name":"Z","keywords":[1]}, {"id":"w","name":"W","smsSenders":null},
            {"id":"example","name":"Example","domains":["example.com"]}]"#;
        let (entries, skipped) = parse_local(mixed).unwrap();
        assert_eq!((entries.len(), skipped), (1, 5));
        assert_eq!(entries[0]["id"], "example");
    }

    #[test]
    fn local_entries_can_override_and_make_senders_ambiguous() {
        // A local entry with an existing SMS sender name makes it ambiguous: neither service gets it
        let (svc, _) = Services::with_local(
            r#"[{"id":"mybank","name":"MyBank","smsSenders":["PayPal"],"noAuto":true}]"#,
        );
        assert_eq!(svc.by_sms_sender("PayPal"), None);
        assert!(svc.by_id("mybank").unwrap().no_auto);
        let (svc, _) = Services::with_local(
            r#"[{"id":"shop","name":"Shop","finance":true},{"id":"paypal","name":"PayPal","noAuto":false}]"#,
        );
        assert!(svc.by_id("shop").unwrap().no_auto);
        assert!(!svc.by_id("paypal").unwrap().no_auto);
    }
}
