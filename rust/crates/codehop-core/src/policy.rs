//! What happens with a new code: how far its sender can be trusted, whether it is a bank / payment / TAN code,
//! whether it may be filled in and submitted on its own, and how the apps present it.
//!
//! Merges the decisions of `companion/src/ingest.js`, `Policy.kt` and `extension/lib/pipeline.js`:
//!
//! - Invariant (all three): spam, unverified, finance and TAN codes are never submitted automatically, never
//!   auto-copied, never sent as heads-up notifications and never offered as inline autofill.
//! - Mail is trusted only when the sender maps to a site, the mail was not in spam and the topmost
//!   Authentication-Results header verifies the sender domain (DMARC/DKIM); Microsoft's own mail delivered
//!   inside Outlook.com without such a header counts as genuine (all three).
//! - TAN / payment wording uses the companion's and `Policy.kt`'s rule (Unicode letters and digits as word
//!   boundaries, so "Überweisung" and "Instagram" are handled right). The extension's `PAYMENT_RE` only knew
//!   `[a-z0-9äöüß]` as word characters; it is replaced by this one everywhere, including `origin::is_finance`.
//! - Trust levels (`Trusted` / `Unverified` / `Spam`) come from `Policy.kt`; the companion and the extension
//!   only had the resulting `autoSubmit` and the extension's `verified` / `spam` flags, which [`Verdict`] gives
//!   as well. An SMS is always `Trusted` (there is no sender check to run, as in `Policy.kt`), but it is only
//!   submitted automatically when its service, and so its login domains, are known (as in the companion).
//! - A `finance` flag is also set on the codes the extension builds from mail itself ([`build_code`]); before,
//!   the extension re-derived it from the subject (`preview`) and the service id.

use serde::{Deserialize, Serialize};

use crate::Source;
use crate::extract::{Found, extract_code};
use crate::mail::Message;
use crate::mailauth::sender_verified;
use crate::origin::registrable;
use crate::services::{Service, Services};
use crate::store::{Code, CodeStore, NewCode};

/// How far the sender of a code can be trusted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Trust {
    /// SMS, or a mail whose sender domain passed DMARC/DKIM and that was not in the spam folder.
    Trusted,
    /// Mail whose sender could not be verified (no aligned DMARC/DKIM pass, or an unknown sender).
    Unverified,
    /// Mail from the spam / junk folder.
    Spam,
}

/// Why a code is shown with a warning instead of being offered right away.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Caution {
    Spam,
    Unverified,
    Finance,
}

/// The decision about one code.
#[derive(Clone, Debug, PartialEq)]
pub struct Verdict<'a> {
    pub trust: Trust,
    /// Bank or payment service, or TAN / payment wording: never used without a click.
    pub finance: bool,
    pub service: Option<&'a Service>,
    /// Login domains the code may be used on (empty for [`classify_companion`], whose codes carry their own).
    pub domains: Vec<String>,
    /// May be filled in and submitted without a click on a page of `domains`.
    pub auto_submit: bool,
}

const PAYMENT_WORDS: &[&str] = &[
    "mtan",
    "tan",
    "pushtan",
    "überweisung",
    "ueberweisung",
    "zahlungsfreigabe",
    "transaktion",
    "transaction",
    "payment",
    "zahlung",
    "auftrag",
];

use crate::js::is_letter_or_number as letter_or_number;

/// Simple case folding (`iu` flags) for the letters of [`PAYMENT_WORDS`].
fn fold(c: char) -> char {
    match c {
        'ſ' => 's',
        '\u{212a}' => 'k',
        _ => {
            let mut l = c.to_lowercase();
            match (l.next(), l.next()) {
                (Some(x), None) => x,
                _ => c,
            }
        }
    }
}

/// TAN / payment approval wording: `(?<![\p{L}\p{N}])(m?tan|pushtan|überweisung|...|auftrag)(?![\p{L}\p{N}])`,
/// case-insensitive. Word boundaries are lookarounds instead of `\b`, which does not treat umlauts ("Überweisung")
/// as letters.
pub fn payment_context(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let folded: Vec<char> = chars.iter().map(|&c| fold(c)).collect();
    (0..chars.len()).any(|p| {
        (p == 0 || !letter_or_number(chars[p - 1]))
            && PAYMENT_WORDS.iter().any(|w| {
                let n = w.chars().count();
                p + n <= chars.len()
                    && w.chars().zip(&folded[p..p + n]).all(|(a, &b)| a == b)
                    && chars.get(p + n).is_none_or(|&c| !letter_or_number(c))
            })
    })
}

/// The text a code is searched in: subject and body, joined by a line break (either may be empty).
pub fn message_text(subject: &str, text: &str) -> String {
    match (subject.is_empty(), text.is_empty()) {
        (false, false) => format!("{subject}\n{text}"),
        (false, true) => subject.to_string(),
        _ => text.to_string(),
    }
}

/// For logs only: the first 2 characters of a code plus a fixed mask, so neither the code nor its length shows.
pub fn redact_code(code: &str) -> String {
    let units: Vec<u16> = code.encode_utf16().take(2).collect();
    String::from_utf16_lossy(&units) + "••••"
}

/// SMS has no sender check to run, so its trust is `Trusted`; banks, payment services and TAN wording still make
/// it a finance code. It is submitted automatically only when the service (and so the login domains) is known.
pub fn classify_sms<'a>(
    services: &'a Services,
    from: &str,
    text: &str,
    origin_domain: Option<&str>,
) -> Verdict<'a> {
    let origin = services.resolve_origin(Source::Sms, from, text, origin_domain);
    let finance = origin.service.is_some_and(|s| s.no_auto) || payment_context(text);
    let auto_submit = !origin.domains.is_empty() && !finance;
    Verdict {
        trust: Trust::Trusted,
        finance,
        service: origin.service,
        domains: origin.domains,
        auto_submit,
    }
}

/// Mail read from Gmail or Outlook: trusted only if the sender maps to a site, the mail was not in spam, and the
/// topmost Authentication-Results header verifies the sender domain. Microsoft's own security mails to
/// Outlook.com often carry no such header at all (internal delivery); those count as genuine when the sender is
/// Microsoft, while mail from outside always gets one.
/// `text` is subject + "\n" + body ([`message_text`]).
pub fn classify_mail<'a>(
    services: &'a Services,
    source: Source,
    from: &str,
    text: &str,
    auth_results: &[String],
    spam: bool,
    origin_domain: Option<&str>,
) -> Verdict<'a> {
    let origin = services.resolve_origin(source, from, text, origin_domain);
    let lower = from.to_lowercase();
    let from_domain = registrable(lower.rsplit('@').next().unwrap_or(""));
    let internal_ms = source == Source::Outlook
        && auth_results.is_empty()
        && origin.service.is_some_and(|s| s.id == "microsoft");
    let trust = if spam {
        Trust::Spam
    } else if !origin.domains.is_empty()
        && (internal_ms || sender_verified(auth_results, from_domain.as_deref()))
    {
        Trust::Trusted
    } else {
        Trust::Unverified
    };
    let finance = origin.service.is_some_and(|s| s.no_auto) || payment_context(text);
    let auto_submit = trust == Trust::Trusted && !finance;
    Verdict {
        trust,
        finance,
        service: origin.service,
        domains: origin.domains,
        auto_submit,
    }
}

/// [`classify_sms`] or [`classify_mail`] for a message and the code found in its [`Message::full_text`].
pub fn classify<'a>(services: &'a Services, msg: &Message, found: &Found) -> Verdict<'a> {
    let text = msg.full_text();
    let origin_domain = found.origin_domain.as_deref();
    match msg.source {
        Source::Sms => classify_sms(services, &msg.from, &text, origin_domain),
        source => classify_mail(
            services,
            source,
            &msg.from,
            &text,
            &msg.auth_results,
            msg.spam,
            origin_domain,
        ),
    }
}

/// A code the paired PC (companion) found. The companion already decided `auto_submit`, which is false for
/// untrusted senders, banks/payment services and TAN wording. Explicit `spam` or `verified` flags are used when
/// sent; otherwise a withheld code that the finance check cannot explain counts as coming from an unverified
/// sender. `finance_flag` is the companion's `finance` field (it sends no message text since 1.2).
pub fn classify_companion<'a>(
    services: &'a Services,
    auto_submit: bool,
    spam: bool,
    verified: Option<bool>,
    service_id: Option<&str>,
    finance_flag: bool,
) -> Verdict<'a> {
    let service = service_id.and_then(|id| services.by_id(id));
    let finance = service.is_some_and(|s| s.no_auto) || finance_flag;
    let trust = if spam {
        Trust::Spam
    } else if verified == Some(false) {
        Trust::Unverified
    } else if auto_submit || finance || verified == Some(true) {
        Trust::Trusted
    } else {
        Trust::Unverified
    };
    let finance = finance || (trust == Trust::Trusted && !auto_submit);
    Verdict {
        trust,
        finance,
        service,
        domains: Vec::new(),
        auto_submit: auto_submit && offered_directly(trust, finance),
    }
}

/// Only trusted, non-finance codes get the fast path (auto-copy, heads-up notification, inline autofill).
pub fn offered_directly(trust: Trust, finance: bool) -> bool {
    trust == Trust::Trusted && !finance
}

/// Warning shown with the code, or `None` for a trusted, ordinary code. Spam beats unverified beats finance.
pub fn caution(trust: Trust, finance: bool) -> Option<Caution> {
    match trust {
        Trust::Spam => Some(Caution::Spam),
        Trust::Unverified => Some(Caution::Unverified),
        Trust::Trusted if finance => Some(Caution::Finance),
        Trust::Trusted => None,
    }
}

/// The sender as stored: "Name <address>" when there is a display name.
fn display_from(msg: &Message) -> String {
    if msg.from_name.is_empty() {
        msg.from.clone()
    } else {
        format!("{} <{}>", msg.from_name, msg.from)
    }
}

/// What the store keeps of a message: code, sender and service, never the subject or text.
pub fn new_code(msg: &Message, found: &Found, verdict: &Verdict) -> NewCode {
    NewCode {
        code: found.code.clone(),
        source: msg.source,
        from: display_from(msg),
        service_id: verdict.service.map(|s| s.id.clone()),
        service_name: verdict.service.map(|s| s.name.clone()),
        domains: verdict.domains.clone(),
        auto_submit: verdict.auto_submit,
        finance: verdict.finance,
        confidence: found.confidence,
        received_at: Some(msg.received_at),
        dedupe_key: (!msg.id.is_empty()).then(|| format!("{}|{}", msg.source.as_str(), msg.id)),
    }
}

/// The common path for every source of the companion: message -> code + origin -> store. `found` is what
/// [`extract_code`] returned for `msg.full_text()` when the source already ran it (Outlook does, to decide whether
/// to load the headers); `None` runs it here. `id` is the id of the new code. Returns the stored code, or `None`
/// when there is no code, or it is a duplicate or too old.
pub fn ingest(
    services: &Services,
    store: &mut CodeStore,
    msg: &Message,
    found: Option<Found>,
    id: String,
    now_ms: i64,
) -> Option<Code> {
    let found = match found {
        Some(f) => f,
        None => extract_code(&msg.full_text(), now_ms)?,
    };
    let verdict = classify(services, msg, &found);
    store.add(new_code(msg, &found, &verdict), id, now_ms)
}

/// A code the extension builds from mail it fetched itself (`pipeline.js buildCode`): id "source:messageId",
/// trust flags for the notification, the subject as `preview`, expiring `ttl_ms` after it was received.
pub fn build_code(
    services: &Services,
    msg: &Message,
    found: Option<Found>,
    now_ms: i64,
    ttl_ms: i64,
) -> Option<Code> {
    let found = match found {
        Some(f) => f,
        None => extract_code(&msg.full_text(), now_ms)?,
    };
    let verdict = classify(services, msg, &found);
    let received_at = if msg.received_at != 0 {
        msg.received_at
    } else {
        now_ms
    };
    let preview_src = if msg.subject.is_empty() {
        &msg.text
    } else {
        &msg.subject
    };
    let mut preview = String::new();
    let mut units = 0;
    let mut in_space = false;
    for c in preview_src.chars() {
        let c = if crate::js::is_space_char(c) {
            if in_space {
                continue;
            }
            in_space = true;
            ' '
        } else {
            in_space = false;
            c
        };
        if units + c.len_utf16() > 80 {
            break;
        }
        units += c.len_utf16();
        preview.push(c);
    }
    Some(Code {
        id: format!("{}:{}", msg.source.as_str(), msg.id),
        code: found.code,
        source: msg.source,
        from: display_from(msg),
        service_id: verdict.service.map(|s| s.id.clone()),
        service_name: verdict.service.map(|s| s.name.clone()),
        domains: verdict.domains,
        auto_submit: verdict.auto_submit,
        finance: verdict.finance,
        confidence: found.confidence,
        received_at,
        added_at: now_ms,
        expires_at: received_at + ttl_ms,
        used: false,
        used_at: None,
        // Trust flags for the OS notification: spam or unverified codes are shown masked there
        spam: Some(msg.spam),
        verified: Some(verdict.trust == Trust::Trusted),
        preview: Some(preview),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn services() -> &'static Services {
        Services::shared()
    }
    const SOURCES: [Source; 3] = [Source::Sms, Source::Gmail, Source::Outlook];

    #[test]
    fn matrix_trust_finance() {
        for trust in [Trust::Trusted, Trust::Unverified, Trust::Spam] {
            for finance in [false, true] {
                let direct = trust == Trust::Trusted && !finance;
                assert_eq!(
                    offered_directly(trust, finance),
                    direct,
                    "{trust:?} {finance}"
                );
                let expected = match trust {
                    Trust::Spam => Some(Caution::Spam),
                    Trust::Unverified => Some(Caution::Unverified),
                    Trust::Trusted if finance => Some(Caution::Finance),
                    Trust::Trusted => None,
                };
                assert_eq!(caution(trust, finance), expected);
            }
        }
    }

    #[test]
    fn sms_ordinary_code_is_offered_directly() {
        let v = classify_sms(
            services(),
            "Microsoft",
            "Ihr Microsoft-Sicherheitscode lautet 8312",
            None,
        );
        assert_eq!(v.trust, Trust::Trusted);
        assert!(!v.finance);
        assert_eq!(v.service.map(|s| s.id.as_str()), Some("microsoft"));
        assert!(offered_directly(v.trust, v.finance));
        assert!(v.auto_submit);
        // Unknown sender: trusted (it is the phone's own SMS) but not submitted automatically, no site to match
        let v = classify_sms(services(), "+4915112345678", "Code 482913", None);
        assert_eq!(v.trust, Trust::Trusted);
        assert!(!v.auto_submit);
    }

    #[test]
    fn payment_wording_with_umlauts_and_word_boundaries() {
        assert!(payment_context("Überweisung freigeben mit Code 482913"));
        assert!(payment_context("Ihre mTAN lautet 718293"));
        assert!(payment_context("pushTAN: 123456"));
        assert!(payment_context("TAN"));
        assert!(payment_context("Auftrag: 1"));
        assert!(!payment_context("Your Instagram code is 123456")); // "tan" inside a word
        assert!(!payment_context("Bestandskunde 123456"));
        assert!(!payment_context("Auftragsbestätigung"));
        assert!(!payment_context("TAN2"));
        assert!(!payment_context("ÄTAN"));
        assert!(!payment_context(""));
        assert!(payment_context("PAYMENT")); // case-insensitive
        assert!(payment_context("puſhtan")); // ſ folds to s in Unicode mode
    }

    const GITHUB_PASS: &str = "mx.google.com; dkim=pass header.d=github.com header.s=pf2023; dmarc=pass (p=REJECT) header.from=github.com";
    const PAYPAL_PASS: &str = "mx.google.com; dkim=pass header.i=@paypal.de header.s=pp; dmarc=pass (p=REJECT) header.from=paypal.de";
    const GITHUB_FAIL: &str = "mx.google.com; dmarc=fail (p=REJECT) header.from=github.com";

    fn mail(source: Source, from: &str, text: &str, auth: &[&str], spam: bool) -> Verdict<'static> {
        let auth: Vec<String> = auth.iter().map(|s| s.to_string()).collect();
        classify_mail(services(), source, from, text, &auth, spam, None)
    }

    #[test]
    fn mail_verified_sender_is_trusted() {
        for source in [Source::Gmail, Source::Outlook] {
            let v = mail(
                source,
                "noreply@github.com",
                "Your GitHub code\nCode: 482913",
                &[GITHUB_PASS],
                false,
            );
            assert_eq!(v.trust, Trust::Trusted);
            assert!(!v.finance);
            assert_eq!(v.service.map(|s| s.id.as_str()), Some("github"));
            assert!(v.auto_submit);
        }
    }

    #[test]
    fn mail_spam_folder_is_spam_even_if_verified() {
        for source in [Source::Gmail, Source::Outlook] {
            let v = mail(
                source,
                "noreply@github.com",
                "Code: 482913",
                &[GITHUB_PASS],
                true,
            );
            assert_eq!(v.trust, Trust::Spam);
            assert!(!v.auto_submit);
        }
    }

    #[test]
    fn mail_failed_or_missing_check_is_unverified() {
        for source in [Source::Gmail, Source::Outlook] {
            assert_eq!(
                mail(
                    source,
                    "noreply@github.com",
                    "Code: 482913",
                    &[GITHUB_FAIL],
                    false
                )
                .trust,
                Trust::Unverified
            );
            assert_eq!(
                mail(source, "noreply@github.com", "Code: 482913", &[], false).trust,
                Trust::Unverified
            );
            // Freemail sender: no site to match, so never trusted
            let friend = ["mx.google.com; dmarc=pass header.from=gmail.com"];
            assert_eq!(
                mail(source, "friend@gmail.com", "Code: 482913", &friend, false).trust,
                Trust::Unverified
            );
        }
    }

    #[test]
    fn mail_finance_sender_and_tan_wording() {
        let bank = mail(
            Source::Gmail,
            "service@paypal.de",
            "Ihr PayPal-Sicherheitscode: 482193",
            &[PAYPAL_PASS],
            false,
        );
        assert_eq!(bank.trust, Trust::Trusted);
        assert!(bank.finance);
        assert!(!bank.auto_submit);
        let tan = mail(
            Source::Gmail,
            "noreply@github.com",
            "Ihre TAN für die Überweisung: 718293",
            &[GITHUB_PASS],
            false,
        );
        assert_eq!(tan.trust, Trust::Trusted);
        assert!(tan.finance);
        assert!(!tan.auto_submit);
    }

    #[test]
    fn outlook_internal_microsoft_mail_without_headers() {
        let from = "account-security-noreply@accountprotection.microsoft.com";
        assert_eq!(
            mail(Source::Outlook, from, "Security code: 4819263", &[], false).trust,
            Trust::Trusted
        );
        // Only Outlook delivers Microsoft's own mail internally; via Gmail the header is always there
        assert_eq!(
            mail(Source::Gmail, from, "Security code: 4819263", &[], false).trust,
            Trust::Unverified
        );
        assert_eq!(
            mail(
                Source::Outlook,
                "noreply@github.com",
                "Code: 482913",
                &[],
                false
            )
            .trust,
            Trust::Unverified
        );
    }

    #[test]
    fn mail_forged_header_below_provider_does_not_count() {
        let auth = [
            "mx.google.com; dmarc=fail (p=REJECT) header.from=paypal.com",
            "mx.google.com; dkim=pass header.i=@paypal.com; dmarc=pass header.from=paypal.com",
        ];
        assert_eq!(
            mail(
                Source::Gmail,
                "service@paypal.com",
                "Code: 482913",
                &auth,
                false
            )
            .trust,
            Trust::Unverified
        );
    }

    #[test]
    fn companion_decision_is_kept() {
        let c =
            |auto: bool, id: Option<&str>, finance: bool, spam: bool, verified: Option<bool>| {
                let v = classify_companion(services(), auto, spam, verified, id, finance);
                (v.trust, v.finance)
            };
        assert_eq!(
            c(true, Some("github"), false, false, None),
            (Trust::Trusted, false)
        );
        // Withheld because of the bank: trusted, finance (known locally, and flagged by the companion)
        assert_eq!(
            c(false, Some("paypal"), false, false, None),
            (Trust::Trusted, true)
        );
        assert_eq!(
            c(false, Some("paypal"), true, false, None),
            (Trust::Trusted, true)
        );
        // Withheld because of TAN wording: only the companion saw the text, its finance flag says so
        assert_eq!(
            c(false, Some("github"), true, false, None),
            (Trust::Trusted, true)
        );
        assert_eq!(c(false, None, true, false, None), (Trust::Trusted, true));
        // Withheld with no explanation: the sender was not trusted
        assert_eq!(
            c(false, Some("github"), false, false, None).0,
            Trust::Unverified
        );
        assert_eq!(c(false, None, false, false, None).0, Trust::Unverified);
        // Explicit flags win
        assert_eq!(c(true, Some("github"), false, true, None).0, Trust::Spam);
        assert_eq!(
            c(true, Some("github"), false, false, Some(false)).0,
            Trust::Unverified
        );
        assert_eq!(
            c(false, Some("github"), false, false, Some(true)),
            (Trust::Trusted, true)
        );
        assert_eq!(
            c(false, Some("github"), true, true, None),
            (Trust::Spam, true)
        );
        // The companion allowed it, but the service is a bank: still never offered directly
        assert!(c(true, Some("paypal"), false, false, None).1);
        let (t, f) = c(true, Some("github"), true, false, None);
        assert!(!offered_directly(t, f));
    }

    fn extraction_cases() -> Vec<serde_json::Value> {
        let text = include_str!("../../../../companion/test/fixtures/extract-cases.json");
        let v: serde_json::Value = serde_json::from_str(text).unwrap();
        v["cases"].as_array().unwrap().clone()
    }

    fn tagged(tag: &str) -> Vec<serde_json::Value> {
        extraction_cases()
            .into_iter()
            .filter(|c| c["tags"].as_array().unwrap().iter().any(|t| t == tag))
            .collect()
    }

    const T0: i64 = 1_800_000_000_000;

    #[test]
    fn tan_cases_are_never_auto_submitted() {
        // Even from a trusted, non-finance sender the payment wording alone must block auto-submit
        let tan = tagged("tan");
        assert!(!tan.is_empty());
        for c in tan {
            let text = c["text"].as_str().unwrap();
            let msg = Message::sms("", "Microsoft", text, T0);
            let item = ingest(
                services(),
                &mut CodeStore::new(),
                &msg,
                None,
                "x".into(),
                T0,
            )
            .unwrap();
            assert_eq!(item.code, c["expected"].as_str().unwrap());
            assert!(
                !item.domains.is_empty(),
                "sender should be trusted, otherwise the check proves nothing"
            );
            assert!(!item.auto_submit);
            assert!(item.finance);
            let v = classify_sms(services(), "Microsoft", text, None);
            assert!(
                v.finance && !offered_directly(v.trust, v.finance),
                "{}",
                c["id"]
            );
        }
    }

    #[test]
    fn finance_sender_cases_are_never_auto_submitted() {
        let finance = tagged("finance");
        assert!(!finance.is_empty());
        for c in finance {
            let from = c["from"].as_str().expect("finance case needs a from");
            assert!(
                services().by_sms_sender(from).is_some_and(|s| s.no_auto),
                "{from} is not a finance service"
            );
            let msg = Message::sms("", from, c["text"].as_str().unwrap(), T0);
            let item = ingest(
                services(),
                &mut CodeStore::new(),
                &msg,
                None,
                "x".into(),
                T0,
            )
            .unwrap();
            assert_eq!(item.code, c["expected"].as_str().unwrap());
            assert!(!item.domains.is_empty(), "sender {from} was not recognised");
            assert!(!item.auto_submit);
        }
    }

    #[test]
    fn ingest_ordinary_trusted_code_is_auto_submitted() {
        let msg = Message::sms(
            "",
            "Microsoft",
            "Ihr Microsoft-Sicherheitscode lautet 8312",
            T0,
        );
        let item = ingest(
            services(),
            &mut CodeStore::new(),
            &msg,
            None,
            "x".into(),
            T0,
        )
        .unwrap();
        assert!(item.auto_submit);
        let msg = Message::sms("", "Microsoft", "Überweisung freigeben mit Code 482913", T0);
        let item = ingest(
            services(),
            &mut CodeStore::new(),
            &msg,
            None,
            "x".into(),
            T0,
        )
        .unwrap();
        assert_eq!(item.code, "482913");
        assert!(!item.auto_submit);
    }

    #[test]
    fn ingest_keeps_no_text_and_dedupes_by_message_id() {
        let mut store = CodeStore::new();
        let msg = Message {
            source: Source::Gmail,
            id: "uid-7".into(),
            from: "noreply@github.com".into(),
            from_name: "GitHub".into(),
            subject: "Your code".into(),
            text: "Code: 482913".into(),
            received_at: T0 - 1000,
            auth_results: vec![GITHUB_PASS.into()],
            spam: false,
        };
        let item = ingest(services(), &mut store, &msg, None, "a".into(), T0).unwrap();
        assert_eq!(item.from, "GitHub <noreply@github.com>");
        assert_eq!(item.service_id.as_deref(), Some("github"));
        assert!(item.auto_submit);
        assert_eq!(item.received_at, T0 - 1000);
        assert!(item.preview.is_none());
        assert!(ingest(services(), &mut store, &msg, None, "b".into(), T0).is_none());
        // A found code passed in is used as it is
        let found = Found {
            code: "999999".into(),
            confidence: 0.5,
            kind: crate::extract::Kind::Digits,
            origin_domain: None,
        };
        let other = Message {
            id: "uid-8".into(),
            ..msg
        };
        assert_eq!(
            ingest(services(), &mut store, &other, Some(found), "c".into(), T0)
                .unwrap()
                .code,
            "999999"
        );
    }

    #[test]
    fn extension_build_code() {
        let msg = Message {
            source: Source::Outlook,
            id: "t1".into(),
            from: "noreply@meinebank.de".into(),
            from_name: String::new(),
            subject: "Ihre TAN".into(),
            text: "Ihre TAN für die Überweisung: 135790".into(),
            received_at: T0,
            auth_results: vec!["x; dmarc=pass header.from=meinebank.de".into()],
            spam: false,
        };
        let c = build_code(services(), &msg, None, T0, 600_000).unwrap();
        assert_eq!(c.code, "135790");
        assert_eq!(c.id, "outlook:t1");
        assert!(!c.auto_submit);
        assert!(c.finance);
        assert_eq!(c.verified, Some(true));
        assert_eq!(c.preview.as_deref(), Some("Ihre TAN"));
        assert_eq!(c.expires_at, T0 + 600_000);

        let unknown = Message {
            from: "noreply@login.meinshop.co.uk".into(),
            subject: "Code".into(),
            text: "Dein Bestätigungscode: 246810".into(),
            auth_results: vec!["x; dkim=pass header.d=mail.meinshop.co.uk".into()],
            ..msg.clone()
        };
        let c = build_code(services(), &unknown, None, T0, 600_000).unwrap();
        assert_eq!(c.domains, ["meinshop.co.uk"]);
        assert!(c.auto_submit);

        let ms = Message {
            from: "account-security-noreply@accountprotection.microsoft.com".into(),
            subject: "Microsoft-Kontosicherheitscode".into(),
            text: "Sicherheitscode: 739204".into(),
            auth_results: vec![],
            ..msg.clone()
        };
        assert!(
            build_code(services(), &ms, None, T0, 600_000)
                .unwrap()
                .auto_submit
        );

        let friend = Message {
            source: Source::Gmail,
            from: "freund@gmail.com".into(),
            subject: "Code".into(),
            text: "Hier dein Code: 112233".into(),
            auth_results: vec!["mx.google.com; dmarc=pass header.from=gmail.com".into()],
            ..msg.clone()
        };
        let c = build_code(services(), &friend, None, T0, 600_000).unwrap();
        assert!(c.domains.is_empty());
        assert!(!c.auto_submit);

        let long = Message {
            subject: format!("a  \t b{}", "x".repeat(100)),
            ..friend
        };
        let c = build_code(services(), &long, None, T0, 600_000).unwrap();
        assert!(c.preview.as_deref().unwrap().starts_with("a b"));
        assert_eq!(c.preview.unwrap().len(), 80);
    }

    #[test]
    fn helpers() {
        assert_eq!(message_text("Subj", "Body"), "Subj\nBody");
        assert_eq!(message_text("", "Body"), "Body");
        assert_eq!(message_text("Subj", ""), "Subj");
        assert_eq!(redact_code("482913"), "48••••");
        assert_eq!(redact_code(""), "••••");
        for source in SOURCES {
            assert_eq!(source.is_mail(), source != Source::Sms);
        }
    }
}
