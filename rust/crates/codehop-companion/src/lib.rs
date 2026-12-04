//! Codehop PC companion: collects one-time codes from SMS, Gmail and Outlook and serves them to the Chrome
//! extension and the Android app. See docs/maintainers/rust.md.
//!
//! The decisions (extraction, sender checks, services, trust policy, mail parsing, the code store rules, pairing
//! rules) are codehop-core's; this crate does the I/O around them: configuration and DPAPI secrets, the HTTP and
//! WebSocket server, Gmail over IMAP IDLE, Outlook over Microsoft Graph, setup, doctor, autostart and the signed
//! self-update.

pub mod app;
pub mod autostart;
pub mod config;
pub mod doctor;
pub mod dpapi;
pub mod i18n;
pub mod imap;
pub mod ingest;
pub mod log;
pub mod names;
pub mod secrets;
pub mod server;
pub mod setup;
pub mod sources;
pub mod store;
pub mod update;
pub mod util;
