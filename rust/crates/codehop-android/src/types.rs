//! Types shared with Kotlin, and the decisions about a single code (SMS, test code, pairing link).

use std::sync::atomic::{AtomicU64, Ordering};

use codehop_core::extract::extract_code;
use codehop_core::pairing;
use codehop_core::policy;
use codehop_core::services::Services;

use crate::CODE_TTL_MS;

/// How far the sender of a code can be trusted (see `codehop_core::policy::Trust`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Trust {
    /// SMS, or a mail whose sender domain passed DMARC/DKIM and that was not in the spam folder.
    Trusted,
    /// Mail whose sender could not be verified (no aligned DMARC/DKIM pass, or an unknown sender).
    Unverified,
    /// Mail from the spam / junk folder.
    Spam,
}

impl From<policy::Trust> for Trust {
    fn from(t: policy::Trust) -> Self {
        match t {
            policy::Trust::Trusted => Trust::Trusted,
            policy::Trust::Unverified => Trust::Unverified,
            policy::Trust::Spam => Trust::Spam,
        }
    }
}

impl From<Trust> for policy::Trust {
    fn from(t: Trust) -> Self {
        match t {
            Trust::Trusted => policy::Trust::Trusted,
            Trust::Unverified => policy::Trust::Unverified,
            Trust::Spam => policy::Trust::Spam,
        }
    }
}

/// Why a code is shown with a warning instead of being offered right away.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Caution {
    Spam,
    Unverified,
    Finance,
}

impl From<policy::Caution> for Caution {
    fn from(c: policy::Caution) -> Self {
        match c {
            policy::Caution::Spam => Caution::Spam,
            policy::Caution::Unverified => Caution::Unverified,
            policy::Caution::Finance => Caution::Finance,
        }
    }
}

/// The two mail providers the user signs in to in the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum MailProvider {
    Google,
    Microsoft,
}

impl MailProvider {
    pub const ALL: [MailProvider; 2] = [MailProvider::Google, MailProvider::Microsoft];

    /// The source name of its codes: `"gmail"` or `"outlook"`.
    pub fn source(self) -> codehop_core::Source {
        match self {
            MailProvider::Google => codehop_core::Source::Gmail,
            MailProvider::Microsoft => codehop_core::Source::Outlook,
        }
    }

    pub(crate) fn index(self) -> usize {
        match self {
            MailProvider::Google => 0,
            MailProvider::Microsoft => 1,
        }
    }
}

/// Source of the local test code ("Send test code").
pub const SOURCE_TEST: &str = "test";

/// A received one-time code as the app keeps it (in memory only, until `expires_at`).
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Code {
    pub id: String,
    pub code: String,
    /// `"sms"`, `"gmail"`, `"outlook"`, `"test"`, or what the paired PC sent.
    pub source: String,
    /// The service, or for a mail whose sender is not verified the display name the sender chose.
    pub service: Option<String>,
    pub from: String,
    pub received_at: i64,
    pub expires_at: i64,
    pub trust: Trust,
    /// From a bank or payment service, or worded as a TAN / payment approval.
    pub finance: bool,
    /// The companion's id when the paired PC knows the code (it came from the PC, or an SMS found here came back
    /// from the PC after forwarding). `None` for codes only this phone knows.
    pub pc_id: Option<String>,
    /// Marked used by any device: shown greyed out, no longer offered in the keyboard strip or the tile.
    pub used: bool,
    /// Local dummy code from "Send test code": never forwarded and never reported to the PC.
    pub test: bool,
    /// Warning shown with the code; `None` for a trusted, ordinary code.
    pub caution: Option<Caution>,
    /// Trusted and not finance: copied without a tap (if the clipboard switch is on), heads-up notification,
    /// offered as inline autofill and by the tile. Everything else takes a tap.
    pub offered_directly: bool,
}

impl Code {
    /// A code with the two derived fields filled in from `trust` and `finance`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        id: String,
        code: String,
        source: &str,
        service: Option<String>,
        from: String,
        received_at: i64,
        expires_at: i64,
        trust: Trust,
        finance: bool,
    ) -> Code {
        Code {
            id,
            code,
            source: source.to_string(),
            service,
            from,
            received_at,
            expires_at,
            trust,
            finance,
            pc_id: None,
            used: false,
            test: false,
            caution: policy::caution(trust.into(), finance).map(Caution::from),
            offered_directly: policy::offered_directly(trust.into(), finance),
        }
    }
}

static SMS_IDS: AtomicU64 = AtomicU64::new(1);

/// Finds the code in an SMS and decides how it is offered. `None` when the SMS holds no code (it then never leaves
/// the phone). Bank, payment and TAN codes are shown but never copied or suggested without a tap.
#[uniffi::export]
pub fn sms_code(from: String, text: String, received_at: i64, now: i64) -> Option<Code> {
    let found = extract_code(&text, now)?;
    let v = policy::classify_sms(
        Services::shared(),
        &from,
        &text,
        found.origin_domain.as_deref(),
    );
    let id = format!(
        "sms-{received_at}-{}",
        SMS_IDS.fetch_add(1, Ordering::Relaxed)
    );
    Some(Code::new(
        id,
        found.code,
        "sms",
        v.service.map(|s| s.name.clone()),
        from,
        received_at,
        received_at + CODE_TTL_MS,
        v.trust.into(),
        v.finance,
    ))
}

/// "Send test code": the dummy code 000 000, trusted, from "Codehop", under the given (translated) service name.
#[uniffi::export]
pub fn test_code(service: String, now: i64) -> Code {
    let mut c = Code::new(
        format!("test-{now}-{}", SMS_IDS.fetch_add(1, Ordering::Relaxed)),
        "000000".into(),
        SOURCE_TEST,
        Some(service),
        "Codehop".into(),
        now,
        now + CODE_TTL_MS,
        Trust::Trusted,
        false,
    );
    c.test = true;
    c
}

/// Why the app refuses a pairing link.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum PairingReason {
    BadUrl,
    HostNotAllowed,
    BadToken,
}

/// The check of an opened pairing link (`codeautofill://pair?url=...&token=...`).
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum PairingCheck {
    /// `display` is host[:port], shown in the confirmation dialog.
    Ok {
        url: String,
        token: String,
        display: String,
    },
    /// `display` is the host if it could be parsed, for the explanatory dialog.
    Rejected {
        reason: PairingReason,
        display: Option<String>,
    },
}

/// The phone only pairs with a companion on the user's own PC: loopback, a private LAN range, the Tailscale CGNAT
/// range or a Tailscale / mDNS name, with a token of at least 16 characters (`codehop_core::pairing::check`).
#[uniffi::export]
pub fn check_pairing(url: String, token: String) -> PairingCheck {
    match pairing::check(&url, &token) {
        pairing::Check::Ok {
            url,
            token,
            display,
        } => PairingCheck::Ok {
            url,
            token,
            display,
        },
        pairing::Check::Rejected { reason, display } => PairingCheck::Rejected {
            reason: match reason {
                pairing::Reason::BadUrl => PairingReason::BadUrl,
                pairing::Reason::HostNotAllowed => PairingReason::HostNotAllowed,
                pairing::Reason::BadToken => PairingReason::BadToken,
            },
            display,
        },
    }
}

/// Address and token of the paired PC (the companion), from the app's settings.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct PcAddress {
    pub url: String,
    pub token: String,
}

/// A request to the paired PC failed.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Error)]
pub enum PcError {
    /// Non-2xx answer; `error` is the companion's stable error code (`{"error":"...","message":"..."}`) if it
    /// sent one. The app turns it into its own translated text.
    Http { status: u16, error: Option<String> },
    /// No answer, or one that is not what the companion sends.
    Io { reason: String },
}

impl std::fmt::Display for PcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PcError::Http {
                status,
                error: Some(e),
            } => write!(f, "HTTP {status} ({e})"),
            PcError::Http {
                status,
                error: None,
            } => write!(f, "HTTP {status}"),
            PcError::Io { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for PcError {}
