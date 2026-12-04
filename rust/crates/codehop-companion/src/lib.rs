//! Codehop PC companion: collects one-time codes from SMS, Gmail and Outlook and serves them to the Chrome
//! extension and the Android app. See docs/maintainers/rust.md.

pub mod config;
pub mod dpapi;
pub mod i18n;
pub mod imap;
pub mod ingest;
pub mod log;
pub mod names;
pub mod secrets;
pub mod server;
pub mod sources;
pub mod store;
pub mod util;
