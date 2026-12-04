//! Native library of the Codehop Android app (`libcodehop_android.so`).
//!
//! Holds everything of the app that is not Android user interface or system service: the decisions of
//! `codehop-core` (code extraction, sender verification, services, trust policy, pairing rules, polling schedule),
//! the in-memory code list with its twin and used rules, the bookkeeping of what is written to the settings, the
//! Gmail and Microsoft Graph clients, the client of the PC companion, the two background loops of the sync
//! service ([`engine::Engine`]), and the updater of the APK distributed on GitHub ([`update::Updater`]).
//!
//! Kotlin keeps the activity, notifications, the clipboard, the autofill service, the Quick Settings tile, the SMS
//! receiver, the foreground service lifecycle, the AppAuth sign-in and the Keystore token store. It calls in
//! through the bindings UniFFI generates (`android/app/src/main/java/click/henrik/codeautofill/core/`) and
//! answers the engine through the [`engine::EngineHost`] callback interface: access tokens, small persistent
//! state, and the codes and status it is to show.
//!
//! See `README.md` of this crate for the build, the binding generation and the versions a release is built with.

pub mod book;
pub mod codes;
pub mod engine;
pub mod http;
pub mod mailclients;
pub mod pc;
mod types;
pub mod update;

pub use types::*;

uniffi::setup_scaffolding!();

/// Lifetime of a code: 10 minutes after it was received, as on the companion.
pub const CODE_TTL_MS: i64 = codehop_core::store::TTL_MS;

/// Milliseconds since the epoch, from the system clock.
pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Locks a mutex even if a thread panicked while holding it (the release build aborts on panic anyway).
pub(crate) fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
