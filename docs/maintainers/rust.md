# Rust architecture (Codehop 2.0)

Codehop 2.0 moves all logic to Rust. Kotlin and JavaScript remain only where
the platform requires them: the Android user interface and system services,
and the Chrome extension's browser-API shell and page DOM access.

## Why

Before 2.0 the same rules lived three times: code extraction, sender
verification, the service list lookup and the trust policy existed in the
companion (JavaScript), the extension (a generated copy plus its own pipeline)
and the Android app (a Kotlin port). Shared fixtures kept them in step, but
every change had to be made and tested three times. In 2.0 there is one
implementation, and the PC companion becomes a single native program without
Node.js.

## Layout

```
rust/
  Cargo.toml                    workspace
  crates/
    codehop-core/               all decisions, no I/O, no async
    codehop-companion/          PC companion (binary), replaced the Node.js companion of 1.x
    codehop-wasm/               WebAssembly bindings for the extension
    codehop-android/            native library for the Android app (UniFFI)
    codehop-release/            maintainer tool: update signing key, update.json, signatures
```

The service list and the shared fixtures live in `shared/services.json` and
`shared/fixtures/`.

Details per crate: the [codehop-core API](#codehop-core-api) below,
[`rust/crates/codehop-android/README.md`](../../rust/crates/codehop-android/README.md)
(what lives in Rust and what in Kotlin, build prerequisites, reproducible builds,
the committed Kotlin bindings) and the doc comments of each crate. The extension
side of `codehop-wasm` is described in its build script,
[`extension/scripts/build-wasm.js`](../../extension/scripts/build-wasm.js).

### codehop-core

Pure functions and plain data, `#![forbid(unsafe_code)]`, no network, no
clock reads (time is passed in), so it compiles unchanged to native, Android
and `wasm32-unknown-unknown`.

| Module | Replaced (1.x) |
|---|---|
| `extract` | `companion/src/extract.js`, `extension/lib/extract.js`, `Extract.kt` |
| `mailauth` | `companion/src/mailauth.js`, `extension/lib/mailauth.js`, `MailAuth.kt` |
| `services` | `companion/src/services.js`, `Services.kt`; `services.json` embedded at build time, `services.local.json` merged at run time by the caller |
| `origin` | `extension/lib/origin.js`, `resolveOrigin`/`registrable` in the companion; public suffix handling |
| `policy` | `companion/src/ingest.js` decisions, `Policy.kt`, `extension/lib/pipeline.js` |
| `mail` | normalising Gmail API JSON, Microsoft Graph JSON and raw RFC 822 messages to one `Message`; HTML to text |
| `schedule` | `PollSchedule.kt`, `extension/lib/burst.js`, the companion's burst settings |
| `store` | `companion/src/store.js` (10-minute lifetime, dedupe, used state) |
| `pairing` | pairing-link parsing and host rules (`Pairing.kt`, `companion/src/pairing.js`) |
| `update` | new in 2.0: signed release manifests for automatic updates (feature `update`) |

The shared fixtures are the contract: `codehop-core` gave exactly the results
of the JavaScript and Kotlin implementations on every case before they were
removed, and `examples/differential.rs` compared them on generated inputs (see
[Data and tests](#data-and-tests)).

### codehop-companion

One executable, `codehop-companion.exe` (Windows, `x86_64-pc-windows-msvc`),
with the subcommands `run` (the default; `run --log` writes `companion.log`
in the data directory), `setup [tokens|gmail|outlook|phone]`, `doctor`,
`autostart install|remove [--what-if]`, `update [--check]` and `--version`. It reads the same
configuration file as the Node.js companion of 1.x
(`%USERPROFILE%\.code-autofill\config.json`, or `CODE_AUTOFILL_HOME`), the
same DPAPI files (`secrets.bin`, `msal-cache.bin` in msal-node's cache shape),
serves the same HTTP and WebSocket API on port 47823 (see
[api.md](../api.md)) and prints the same English and German messages, with
commands naming the executable. Gmail over IMAP IDLE with its own small IMAP
client, Outlook over Microsoft Graph with a browser sign-in (authorization
code with PKCE, loopback redirect `http://localhost:<port>`). `codehop-core`
is built with its `full-encoding` feature here only, so multi-byte charsets
in Gmail mail are decoded without growing the WebAssembly module or the
Android library.

The self-update lives in `src/update/` (design in the module documentation of
`update/mod.rs`): `github.rs` fetches the latest release and streams the
download through `codehop_core::update::Sha256Check`, `swap.rs` renames the
running program to `.old`, the verified `.new` into place and back on a
rollback, and starts the new program through the `Relauncher` trait,
`state.rs` keeps `update-state.json`. The tests (`tests/update.rs`) run
against a fake release API with manifests signed by a test key and a fake
relauncher. The environment variable `CODEHOP_UPDATE_URL` points the updater
at another release API; only debug builds and builds with the cargo feature
`update-url-override` read it, never a release build. Manual end-to-end test:
build the current version and a copy with a higher workspace version, both
with `--release --features update-url-override`; serve a release JSON,
`update.json` (from `codehop-release manifest`, signed with `codehop-release
sign`) and the newer program from a local server; run the older program in a
scratch folder with `CODE_AUTOFILL_HOME` set to a scratch data folder, a free
`port` in its `config.json` and `CODEHOP_UPDATE_URL` pointing at the server;
within 2 to 10 minutes (or at once with `codehop-companion update`) it
replaces itself and `GET /health` reports the new version.

### codehop-wasm

`wasm-bindgen` exports (pinned at `=0.2.130`) of `codehop-core` for the
extension: extraction, the sender check, Gmail and Graph parsing,
`buildCode` with the built-in service list, the origin rules, the mail burst,
code lifetime, the notification mask and `pageView`. Values cross the
boundary as JSON text, so no serialisation code is added on either side. The
JavaScript that remains is the MV3 shell (service worker events, `chrome.*`
calls, sign-in through `chrome.identity`, the requests in `lib/mail.js`) and
the content script's DOM scanning and filling, which needs the page's DOM.

**Worker-side page views.** Only the service worker and the extension pages
(popup, options) load the module. The content script runs in every frame of
every page, where loading it would cost time and memory on pages without a
code field, so it carries no origin rules at all. Instead, every code the
worker hands to a page carries a `view` computed by `pageView` for the tab's
URL as Chrome reports it (`sender.tab.url`): `match`, `foreign`, `display`,
`masked`, `groups`, `autoFill`, `autoSubmit` and `deadline`, plus the page's
`site` (its registrable domain). Nothing a page or a frame says about itself
enters the decision: an embedded frame from another site is judged by the
tab's top-level address, and a page cannot claim another origin. **Fill on this
page** in the popup sends only the code id; the frame then asks the worker
(`code-for-page`), which hands the code out only for the tab's page. The popup
shows the views the worker computes for the active tab.

**Build.** `node extension/scripts/build-wasm.js` builds the crate for
`wasm32-unknown-unknown` with Rust 1.95.0 and runs `wasm-bindgen-cli` of the
pinned version with `--target no-modules` (classic scripts, as the service
worker loads them with `importScripts`). The output, `extension/wasm/`
(`codehop_wasm_bg.wasm`, `codehop_wasm.js`, `BUILD.json`), is committed, so
the extension loads unpacked without a Rust toolchain. `BUILD.json` records
the toolchain, a hash of the inputs (codehop-core, codehop-wasm, their
`Cargo.lock` entries, the release profile, `shared/services.json`) and the
hashes of both files; `node extension/scripts/sync-shared.js --check` uses it
to tell without Rust whether the module is stale, and
`node extension/scripts/build-wasm.js --check` rebuilds into a temporary
folder and fails if the committed files differ. The manifest's
`extension_pages` CSP carries `'wasm-unsafe-eval'`, which MV3 needs to
instantiate WebAssembly.

**Reproducible on Windows only.** Panic locations carry source paths, so the
build remaps every source folder to a fixed name (`/rustc/<commit>/`,
`/cargo/<crate>/`, `/codehop/...`); the same bytes come out from any checkout
folder and target directory. The build host still changes the bytes: Cargo
mixes the host triple into the metadata of proc-macro crates (`serde_derive`,
wasm-bindgen's macro), every crate that uses them inherits it in its symbol
hashes, and those decide the order in which LLVM sees the functions. The
committed module is therefore built on `x86_64-pc-windows-msvc`, and the CI
Extension job and the release check it on `windows-latest`. The files
`codehop-core` embeds (`shared/services.json`, `data/psl-trie.txt`) are kept
LF on every checkout through `.gitattributes`, so `core.autocrlf` does not
change them.

### codehop-release

A small binary for maintainers and the release workflow (`publish = false`):
`keygen --out <file>` makes the Ed25519 update signing key (the private seed
goes to the file only, the public key to stdout), `manifest` writes
`update.json` for a release, `sign --key-env VAR <file>` signs it with the key
from an environment variable and `verify (--pubkey B64 | --trusted) <file>
<sigfile>` checks a signature. See
[releasing.md](releasing.md#update-signing-key).

### codehop-android

A `cdylib` built with `cargo-ndk` for `arm64-v8a`, `armeabi-v7a` and
`x86_64`, with Kotlin bindings generated by UniFFI. It holds the core plus
the mail clients (Gmail REST, Microsoft Graph), the PC long-poll client and
the polling loops. Kotlin keeps the Activity, notifications, the autofill
service, the Quick Settings tile, the SMS receiver, the foreground service
lifecycle, AppAuth sign-in and the Keystore-encrypted token store; it hands
access tokens to Rust and receives codes and status through callbacks.

The `update` module is the updater of the APK from GitHub: `Updater::check`
reads the latest published release from `api.github.com`, checks
`update.json` with `codehop_core::update::verify_manifest`, `is_newer` and the
Android `versionCode`, and streams the APK through `Sha256Check` into the
app's cache; `update_schedule` and `update_job_due` time the JobScheduler
jobs. Kotlin decides whether the updater exists at all (release certificate,
not debuggable, Gradle property `codehop.updater`), runs the jobs, shows the
notification and installs through a PackageInstaller session. Details and
the emulator end-to-end test: the crate's README.

## Rules

- No behaviour change without a fixture or test that shows it.
- Every crate: `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test`.
- No `unsafe` outside the narrow FFI and DPAPI layers.
- TLS through `rustls` only; no OpenSSL.
- Old implementations are deleted only after the Rust replacement passes the
  same tests in CI.

## codehop-core API

Kept current by the crate's author; the doc comments in the source are the
reference. All functions are pure: time is an `i64` of epoch milliseconds
passed in, ids are passed in, nothing reads a clock, the network or files.
Types derive `Clone`, `Debug`, `PartialEq` and serde (`camelCase` field names,
the same JSON shape as the Node.js companion) unless noted.

Crate root: `pub use mail::Message; pub use services::{Service, Services};
pub use store::{Code, CodeStore}; pub enum Source { Sms, Gmail, Outlook }`
(serde `"sms" | "gmail" | "outlook"`, `Source::as_str()`).

### extract

- `enum Kind { WebOtp, Prefixed, Split, Digits, Alnum }` (serde `"webotp"`, `"prefixed"`, ...).
- `struct Found { code: String, confidence: f64, kind: Kind, origin_domain: Option<String> }`.
- `fn extract_code(text: &str, now_ms: i64) -> Option<Found>`: `extractCode`; `now_ms` only gives the current year (UTC) for the footer-year rule.
- `fn extract_code_for_year(text: &str, current_year: i32) -> Option<Found>`: the same with the year given.
- `fn normalize(text: &str) -> String`, `const KEYWORDS: &[&str]`, `fn year_of(epoch_ms: i64) -> i32`.

### mailauth

- `struct AuthResult { method: String, result: String, props: BTreeMap<String, String> }`.
- `fn parse_auth_results(header: &str) -> Vec<AuthResult>`.
- `fn sender_verified<S: AsRef<str>>(auth_results: &[S], from_domain: Option<&str>) -> bool`: topmost header only.

### origin

- `fn registrable(host_or_domain: &str) -> Option<String>`: eTLD+1 by the full Public Suffix List (private section included, as tldts with `allowPrivateDomains`); accepts hosts, `user@host`, `host:port` and http(s) URLs; `None` for IPs, single labels, bare suffixes and invalid hosts.
- `fn normalize_host(value: &str) -> String`, `fn host_of(page_url: &str) -> String`.
- `fn host_matches<S: AsRef<str>>(host: &str, domains: &[S]) -> bool`: host equals or is below a listed domain that has a registrable domain.
- `fn matches_here(code: &Code, page_url: &str) -> bool`, `fn foreign_here(code: &Code, page_url: &str) -> bool`.
- `fn mask_code(value: &str) -> String`, `fn group_code(value: &str) -> Vec<String>`, `fn display_code(code: &Code, page_url: &str) -> String`.
- `fn is_finance(code: &Code) -> bool`, `fn site_of(page_url: &str) -> Option<String>`, `fn site_listed<S: AsRef<str>>(page_url: &str, sites: &[S]) -> bool`.
- `struct AutoSettings { now: i64, max_age_ms: i64, auto_submit: bool, no_auto_submit_sites: Vec<String> }`, `AutoSettings::at(now)` (defaults: 5 minutes, auto-submit on, no excluded sites).
- `fn should_auto_fill(code: &Code, page_url: &str, s: &AutoSettings) -> bool`, `fn should_auto_submit(...) -> bool`, `const AUTO_MAX_AGE_MS: i64`.

### services

- `struct Service { id, name: String, domains, mail_domains, sms_senders, keywords: Vec<String>, no_auto: bool }` (all lower case, ambiguous SMS senders removed).
- `struct Services`: `Services::builtin()` (embedded `services.json`), `Services::shared() -> &'static Services`, `Services::with_local(local_json: &str) -> (Services, LocalReport)` (local entries first, invalid ones skipped), `Services::from_entries(local: &[serde_json::Value])`.
- `struct LocalReport { loaded: usize, skipped: usize, error: Option<String> }`, `fn parse_local(json: &str) -> Result<(Vec<serde_json::Value>, usize), String>`, `fn is_valid_entry(v: &serde_json::Value) -> bool`.
- `Services::{all, by_id, by_domain, by_sms_sender, by_text}` -> `Option<&Service>`; `Services::resolve_origin(source: Source, from: &str, text: &str, origin_domain: Option<&str>) -> Origin<'_>`.
- `struct Origin<'a> { service: Option<&'a Service>, domains: Vec<String> }` (not serde).
- `const FINANCE: &[&str]`, `const GENERIC_MAILERS: &[&str]`, `fn is_generic_mailer(domain: Option<&str>) -> bool`; `registrable` re-exported.

### policy

- `enum Trust { Trusted, Unverified, Spam }`, `enum Caution { Spam, Unverified, Finance }` (serde lower case).
- `struct Verdict<'a> { trust: Trust, finance: bool, service: Option<&'a Service>, domains: Vec<String>, auto_submit: bool }` (not serde).
- `fn payment_context(text: &str) -> bool`, `fn message_text(subject: &str, text: &str) -> String`, `fn redact_code(code: &str) -> String`.
- `fn classify_sms(services, from: &str, text: &str, origin_domain: Option<&str>) -> Verdict`.
- `fn classify_mail(services, source: Source, from: &str, text: &str, auth_results: &[String], spam: bool, origin_domain: Option<&str>) -> Verdict`.
- `fn classify(services, msg: &Message, found: &Found) -> Verdict`: SMS or mail by `msg.source`.
- `fn classify_companion(services, auto_submit: bool, spam: bool, verified: Option<bool>, service_id: Option<&str>, finance_flag: bool) -> Verdict`.
- `fn offered_directly(trust: Trust, finance: bool) -> bool`, `fn caution(trust: Trust, finance: bool) -> Option<Caution>`.
- `fn new_code(msg: &Message, found: &Found, verdict: &Verdict) -> NewCode`.
- `fn ingest(services, store: &mut CodeStore, msg: &Message, found: Option<Found>, id: String, now_ms: i64) -> Option<Code>`: the companion's `ingest()`; `found: None` runs `extract_code` on `msg.full_text()`.
- `fn build_code(services, msg: &Message, found: Option<Found>, now_ms: i64, ttl_ms: i64) -> Option<Code>`: the extension's `buildCode()` (id "source:messageId", `spam`, `verified`, `preview`, `finance`).

### mail

- `struct Message { source: Source, id, from, from_name, subject, text: String, received_at: i64, auth_results: Vec<String>, spam: bool }` (`Default`; missing JSON fields default); `Message::sms(id, from, text, received_at)`, `Message::full_text()`.
- `fn from_rfc822(raw: &[u8], source: Source, id: &str, internal_date: Option<i64>, spam: bool, now_ms: i64) -> Message`: the text the 1.x companion's mailparser gave (text/plain and delivery-status parts that are not attachments, inline HTML outside multipart/alternative converted and added, inline embedded messages with their header lines, format=flowed unwrapped by `fn decode_flowed(input: &str, del_sp: bool) -> String`); all inline HTML converted when there is no text part. Charsets beyond mail-parser's built-in ones need the `full-encoding` feature (the companion turns it on). Quoted-printable soft line breaks right before a boundary are guarded (mail-parser 0.11 overflowed on them).
- `struct Parsed { message: Message, text_from_html: bool, skip: bool }`; `fn parse_rfc822(..same as from_rfc822..) -> Parsed`, `fn parse_gmail(json, now_ms) -> Parsed`, `fn parse_graph(json, spam, now_ms) -> Parsed`: the same messages plus `text_from_html` (no text/plain part with text, the text is converted HTML). A flag on `Message` itself would break the struct literals other crates write.
- `Message.text` from all three sources has `\n` line breaks only (`\r\n` and a lone `\r` become `\n`, as in Node's mailparser); extraction gives the same results either way.
- `struct GmailMessage { message: Message, skip: bool }` (skip: SENT or DRAFT); `fn from_gmail(json: &serde_json::Value, now_ms: i64) -> GmailMessage`.
- `fn from_graph(json: &serde_json::Value, spam: bool, now_ms: i64) -> Message`, `fn auth_results_from_headers(headers: &serde_json::Value) -> Vec<String>`.
- `struct GmailHistory { ids: Vec<String>, history_id: Option<String> }`, `fn gmail_history(json: &serde_json::Value) -> GmailHistory`.
- `fn html_to_text(html: &str) -> String` (block elements and `<br>` make lines, inline elements such as `<b>`, `<span>`, `<a>` add no space, comments and scripts leave nothing), `fn parse_address(v: &str) -> (String, String)` (name, lower-case address), `fn b64url_to_utf8(data: &str) -> String`, `fn parse_rfc3339_ms(s: &str) -> Option<i64>`.

### schedule

- `const BURST_INTERVAL_MS, BURST_WINDOW_MS, IDLE_INTERVAL_MS, RECHECK_MS: i64` (Android values).
- `struct PollConfig { burst_interval_ms, burst_window_ms, idle_interval_ms, recheck_ms: i64 }`, `PollConfig::ANDROID`, `PollConfig::companion(poll_seconds: i64, burst_seconds: i64, burst_interval_seconds: i64)`.
- `struct Plan { poll_now: bool, wait_ms: i64 }`; free functions (Android config) and `PollConfig` methods: `burst_until(now, current) -> i64`, `in_burst(now, burst_until) -> bool`, `interval(now, burst_until, screen_on) -> Option<i64>`, `plan(now, last_poll, burst_until, screen_on) -> Plan`.
- Extension burst: `fn waiting_domains<S: AsRef<str>>(hosts: &[S]) -> Vec<String>`, `fn code_matches(code_domains: &[String], waiting: &[String]) -> bool`, `fn ends_burst(code_domains: Option<&[String]>, waiting: &[String]) -> bool`, `struct BurstState { until: i64, found: bool }`, `fn should_poll(state: Option<&BurstState>, now: i64) -> bool`.

### store

- `const TTL_MS: i64 = 600_000`.
- `struct NewCode { code: String, source: Source, from: String, service_id, service_name: Option<String>, domains: Vec<String>, auto_submit, finance: bool, confidence: f64, received_at: Option<i64>, dedupe_key: Option<String> }`.
- `struct Code { id, code: String, source: Source, from: String, service_id, service_name: Option<String>, domains: Vec<String>, auto_submit, finance: bool, confidence: f64, received_at, added_at, expires_at: i64, used: bool, used_at: Option<i64>, spam, verified: Option<bool>, preview: Option<String> }` (the last three only for the extension's own codes, skipped in JSON when `None`).
- `struct CodeStore`: `new()`, `add(entry: NewCode, id: String, now: i64) -> Option<Code>` (`None`: duplicate or too old; the caller emits the "code" event), `mark_used(id: &str, now: i64) -> MarkUsed`, `recent(now) -> Vec<Code>` (newest first), `prune(now)`, `get(id) -> Option<&Code>`, `len()`, `is_empty()`, `seen_len()`, `seen_keys()`.
- `enum MarkUsed { Unknown, Newly(Code), Already(Code) }` (`Newly`: emit "used"), `fn dedupe_hash(key: &str) -> String` (SHA-256, base64url).

### pairing

- `const MIN_TOKEN_LENGTH: usize = 16`.
- `fn ipv4(host: &str) -> Option<[u8; 4]>`, `fn is_pairing_host(host: &str) -> bool`, `fn is_pairing_url(url: &str) -> bool`, `fn token_ok(token: &str) -> bool`.
- `struct PairingUrl { scheme: String, host: String, port: Option<u16>, path: String }`, `fn parse_pairing_url(url: &str) -> Option<PairingUrl>`.
- `struct PairingLink { url: String, link: String }`, `enum LinkError { Address, Token }`, `fn pairing_link(host: &str, port: i64, token: &str) -> Result<PairingLink, LinkError>`.
- `enum Check { Ok { url, token, display: String }, Rejected { reason: Reason, display: Option<String> } }`, `enum Reason { BadUrl, HostNotAllowed, BadToken }`, `fn check(url: &str, token: &str) -> Check` (the app's `Pairing.check`).
- `struct Interface { name: String, address: String, ipv4: bool, internal: bool }`, `struct Candidate { name: String, ip: String }`, `fn candidate_addresses(interfaces: &[Interface]) -> Vec<Candidate>`.

### update

Only with the cargo feature `update`, which the companion, the Android library
and `codehop-release` turn on; the extension's WebAssembly module is built
without it and does not carry Ed25519. Dependencies: `ed25519-dalek` 3 (no
default features: no precomputed tables, no zeroize) and the crate's `sha2`.

Each published release carries `update.json` and `update.json.sig` (standard
Base64 of the 64-byte Ed25519 signature over the exact bytes of
`update.json`). The manifest:
`{"schema":1,"version":"2.0.1","released":"<RFC 3339 UTC>","files":{"android":{"name":"codehop-2.0.1.apk","size":N,"sha256":"<hex>","versionCode":5},"companion-windows-x64":{"name":"codehop-companion.exe","size":N,"sha256":"<hex>"}}}`.
The release workflow lists the APK only when it is signed with the release key.

- `const TRUSTED_KEYS: &[[u8; 32]]`: the accepted Ed25519 public keys (a list for key rotation). Empty until the
  release key exists; then every manifest is refused with `NoTrustedKey`.
- `const SCHEMA: u64 = 1`, `const COMPANION_WINDOWS_X64: &str = "companion-windows-x64"`, `const ANDROID: &str = "android"`,
  `const MAX_MANIFEST_BYTES: usize` (64 KiB, checked before the signature), `const MAX_FILE_BYTES: u64` (1 GiB),
  `const CHECK_INTERVAL_MS: i64` (one day), `const CHECK_JITTER_MS: i64` (two hours).
- `struct Manifest { schema: u64, version: String, released: String, files: BTreeMap<String, FileEntry> }`;
  `validate() -> Result<(), UpdateError>`, `file(key) -> Option<&FileEntry>`, `released_ms() -> Option<i64>`.
  Unknown JSON fields are ignored.
- `struct FileEntry { name: String, size: u64, sha256: String, version_code: Option<u64> }` (serde `versionCode`,
  required for `android`, 1 to `i32::MAX`); `name` must pass `fn is_plain_file_name(name: &str) -> bool` (1 to 128
  ASCII letters, digits, `.`, `_`, `+`, `-`, starting with a letter or digit, not ending with `.`: no separators, no
  colon, no `..`); `size` 1 to `MAX_FILE_BYTES`; `sha256` 64 lower-case hex digits; keys lower-case letters, digits, `-`.
- `fn verify_manifest(json: &[u8], sig_b64: &str) -> Result<Manifest, UpdateError>`: size limit, then the signature
  by any of `TRUSTED_KEYS` (`verify_strict`: no weak keys, no non-canonical signatures), then parsing and `validate`
  (schema 1, SemVer version, RFC 3339 UTC time, at least one file, well-formed entries). `fn verify_manifest_with(json,
  sig_b64, keys: &[[u8; 32]])` takes the keys (tests, `codehop-release`).
- `enum UpdateError { NoTrustedKey, TooLarge, SignatureFormat, BadSignature, Json(String), Schema(u64),
  Version(String), Released(String), NoFiles, File { key: String, problem: FileProblem }, ExpectedHash,
  SizeMismatch { expected: u64, actual: u64 }, HashMismatch }` (`Display`, `std::error::Error`; not serde),
  `enum FileProblem { Key, Name, Size, Sha256, VersionCode }`.
- `fn is_newer(current: &str, candidate: &str) -> bool`: SemVer 2.0 precedence, strictly greater; equal (also when
  only build metadata differs) and lower are not newer; a pre-release candidate is never offered to a stable install
  (a pre-release install gets newer pre-releases and releases); `false` if either does not parse (also a leading
  `v`). `fn is_valid_version(version: &str) -> bool`.
- `struct Sha256Check`: `new()`, `update(&mut self, chunk: &[u8])`, `len()`, `is_empty()`,
  `finish(self, expected_hex: &str, expected_size: u64) -> Result<(), UpdateError>` (size first, then hash; hex in
  either case), `finish_entry(self, &FileEntry)`. `fn sha256_hex(bytes: &[u8]) -> String`.
- `fn check_due(now_ms: i64, last_check_ms: i64, interval_ms: i64) -> bool`: due after `interval_ms`, and when there
  was no check yet (`last_check_ms <= 0`) or the last check lies in the future (clock set back).
  `fn jitter_ms(seed: u64, max_ms: i64) -> i64`: deterministic jitter in `0..max_ms` (SplitMix64); the caller passes
  the seed, for example `check_due(now, last, CHECK_INTERVAL_MS + jitter_ms(seed, CHECK_JITTER_MS))`.

### Data and tests

- `data/psl-trie.txt`: the Public Suffix List as tldts ships it, regenerated with
  `node data/gen-psl.js <folder of the tldts package>` after a tldts update (see the script's header).
- `tests/fixtures.rs` runs the shared fixtures; `examples/differential.rs` plus `tools/differential.js` compare
  codehop-core with the JavaScript originals on generated inputs (extraction, registrable domains, every PSL
  rule, Authentication-Results parsing, payment wording, SMS senders, origins, pairing URLs and the whole
  `ingest()` decision):
  `cargo build --release --example differential -p codehop-core`, then
  `node rust/crates/codehop-core/tools/differential.js <target>/release/examples/differential[.exe] 100000`
  with `CODEHOP_JS_COMPANION` set to the `companion/` folder of a 1.x checkout (see the script's header).
