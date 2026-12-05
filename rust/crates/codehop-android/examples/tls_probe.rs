//! Checks name resolution and TLS (rustls, webpki-roots) of the app's HTTP client on a device or emulator: asks
//! Gmail and Microsoft Graph for a profile with a token that is not valid and expects their 401.
//!
//! ```text
//! cargo ndk -t x86_64 build --release --example tls_probe -p codehop-android
//! adb -e push <target>/x86_64-linux-android/release/examples/tls_probe /data/local/tmp/
//! adb -e shell /data/local/tmp/tls_probe
//! ```

use codehop_android::http::{Http, HttpError, Timeouts};

fn main() {
    let http = Http::new();
    let mut ok = true;
    for url in [
        "https://gmail.googleapis.com/gmail/v1/users/me/profile",
        "https://graph.microsoft.com/v1.0/me/mailFolders/inbox/messages?$top=1",
    ] {
        match http.get(url, "not-a-valid-token", &[], Timeouts::ms(10_000, 20_000)) {
            Err(HttpError::Status { status: 401, .. }) => println!("ok   401 from {url}"),
            other => {
                ok = false;
                println!("FAIL {url}: {other:?}");
            }
        }
    }
    std::process::exit(if ok { 0 } else { 1 });
}
