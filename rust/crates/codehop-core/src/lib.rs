//! Codehop's decisions without I/O, shared by the PC companion, the Chrome extension (WebAssembly) and the Android
//! app: code extraction, sender verification, the service list, origin binding, the trust policy, mail
//! normalisation, the polling schedule, the code store, the pairing rules and the trust rules of automatic updates.
//!
//! Every function is pure. Time is passed in as `i64` epoch milliseconds, ids are passed in, nothing reads a clock,
//! the network or the file system, so the crate builds unchanged for native targets, Android and
//! `wasm32-unknown-unknown`. See `docs/maintainers/rust.md` for the architecture and the API overview.
//!
//! The rules are ports of the JavaScript and Kotlin implementations of Codehop 1.x. Where those differed, the
//! module documentation says which behaviour was kept and why.

#![forbid(unsafe_code)]

pub mod extract;
pub mod mail;
pub mod mailauth;
pub mod origin;
pub mod pairing;
pub mod policy;
pub mod schedule;
pub mod services;
pub mod store;
#[cfg(feature = "update")]
pub mod update;

mod b64;
mod js;
mod psl;

pub use mail::Message;
pub use services::{Service, Services};
pub use store::{Code, CodeStore};

use serde::{Deserialize, Serialize};

/// Where a message came from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// An SMS, forwarded by the phone or read on it.
    #[default]
    Sms,
    /// A Gmail message (IMAP on the PC, the Gmail API in the extension and the app).
    Gmail,
    /// An Outlook.com message (Microsoft Graph).
    Outlook,
}

impl Source {
    /// The name used in the JSON API and in dedupe keys: `"sms"`, `"gmail"` or `"outlook"`.
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Sms => "sms",
            Source::Gmail => "gmail",
            Source::Outlook => "outlook",
        }
    }

    /// Mail (Gmail or Outlook) as opposed to SMS.
    pub fn is_mail(self) -> bool {
        self != Source::Sms
    }
}

impl std::fmt::Display for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}
