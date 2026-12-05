# Contributing to Codehop

Thank you for contributing. The most valuable contributions are usually
small: a missing service, a code format the extractor gets wrong, or a login
page where the one-time code field is not detected. This guide covers the
path from clone to pull request.

Questions about setup or usage belong in
[Discussions](https://github.com/Henner4746/code-autofill/discussions); see
[SUPPORT.md](.github/SUPPORT.md).

## Repository layout

| Path                            | Contents                                                                                  |
| ------------------------------- | ----------------------------------------------------------------------------------------- |
| `android/`                      | Android app: Kotlin user interface and system services around the native library         |
| `extension/`                    | Chrome MV3 extension: sign-in, code field detection, fill and submit                      |
| `extension/wasm/`               | The extension's WebAssembly module built from `codehop-wasm` (generated, committed)       |
| `rust/crates/codehop-core/`     | All decisions: extraction, sender check, services, origin rules, policy, mail parsing     |
| `rust/crates/codehop-companion/` | Optional PC companion `codehop-companion.exe`: SMS from the phone, Gmail IMAP, Outlook, local API |
| `rust/crates/codehop-wasm/`     | WebAssembly bindings of `codehop-core` for the extension                                  |
| `rust/crates/codehop-android/`  | Native library of the Android app (UniFFI): mail and PC clients, polling loops            |
| `shared/`                       | `services.json` and the shared test cases in `fixtures/`                                  |
| `docs/`                         | Architecture, setup and troubleshooting guides; also the GitHub Pages site                |
| `scripts/`                      | Repository checks: `check-versions.js`, `check-privacy.js`                                |
| `tools/lint/`                   | ESLint setup for all JavaScript; its only dependencies live here                         |
| `store/`, `fastlane/`           | Store listings and submission notes for the Android app                                   |
| `assets/`                       | Logo, screenshots, the architecture diagram and their sources                             |

The Rust architecture, and what stays in Kotlin and JavaScript, is described in
[docs/maintainers/rust.md](docs/maintainers/rust.md).

## Development setup

**Requirements:**

- [rustup](https://rustup.rs) with Rust 1.85 or newer (the workspace's
  minimum). Releases, and the CI jobs that build the extension's WebAssembly
  module and the Android library, use Rust 1.95.0.
- Node.js 22 or newer for the extension tests, the repository checks and
  ESLint. The companion itself needs no Node.js.
- Chrome 116 or newer.
- For the Android app: JDK 17, the Android SDK (minSdk 30), the Android NDK
  28.2.13676358 and cargo-ndk 4.1.2 (see below).

Windows 11 is the primary platform: the companion stores its secrets with
Windows DPAPI and is built for Windows only. `codehop-core` has no
platform-specific code, and `cargo test --workspace` also runs on Linux (CI
runs it on Ubuntu and Windows).

### Companion

```bash
git clone https://github.com/Henner4746/code-autofill.git
cd code-autofill/rust
cargo run -p codehop-companion -- setup     # interactive; or: setup tokens|gmail|outlook|phone
cargo run -p codehop-companion              # runs the companion in the foreground
cargo run -p codehop-companion -- doctor    # read-only self-check
```

A release build is what the release workflow ships:
`cargo build --release -p codehop-companion` writes
`rust/target/release/codehop-companion.exe`.

Your local configuration lives in `%USERPROFILE%\.code-autofill\config.json`
(or in the folder named by `CODE_AUTOFILL_HOME`). It is outside the
repository on purpose. Do not move it in. To try changes without touching
your own setup, point `CODE_AUTOFILL_HOME` at a scratch folder and set
another `port` there.

### Chrome extension

Open `chrome://extensions`, enable *Developer mode*, click *Load unpacked*
and select the `extension/` folder. Sign in under *Accounts*, or paste the
extension token printed by `codehop-companion setup tokens` under *Advanced*
to use the companion (German UI: *Konten*, *Erweitert*).

The extension's decisions come from `codehop-core` through WebAssembly. The
module in `extension/wasm/` is committed, so loading the extension and
running its tests needs no Rust toolchain. After a change to
`rust/crates/codehop-core`, `rust/crates/codehop-wasm`, their entries in
`rust/Cargo.lock` or `shared/services.json`, rebuild it and commit the result:

```bash
rustup toolchain install 1.95.0 --target wasm32-unknown-unknown
cargo install --locked wasm-bindgen-cli --version 0.2.130
node extension/scripts/build-wasm.js
```

The build is reproducible, but only on the same build host: Cargo mixes the
host triple into the metadata of proc-macro crates, which changes the order of
functions in the module. The committed module is built on
`x86_64-pc-windows-msvc`, so build it on 64-bit Windows. CI and the release
workflow run `node extension/scripts/build-wasm.js --check` on Windows and fail
when the committed files differ from a fresh build.
`node extension/scripts/sync-shared.js --check` checks without Rust that
`extension/wasm/BUILD.json` matches the current sources.

### Android app

Gradle builds the native library with `cargo ndk` for `arm64-v8a`,
`armeabi-v7a` and `x86_64` and packs it into the APK:

```bash
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
cargo install cargo-ndk --version 4.1.2 --locked
cd android
./gradlew assembleDebug
```

The NDK version is pinned in `android/app/build.gradle.kts` (`ndkVersion`).
`-Pcodehop.skipRust=true` builds without the library (the APK then does not
run). The Kotlin bindings in
`android/app/src/main/java/click/henrik/codeautofill/core/` are generated and
committed; after a change of the exported Rust API, regenerate them with
`./gradlew generateRustBindings`. Details:
[rust/crates/codehop-android/README.md](rust/crates/codehop-android/README.md).

The project's public client IDs live in `android/.../Config.kt` and
`extension/config.js`. The Google Android client is bound to the release
signing key, so a debug build needs your own Google client ID, entered under
*Advanced* in the app (see [docs/own-oauth-client.md](docs/own-oauth-client.md)). Never commit a client
secret; the app and the extension use public clients only.

## Running tests

Rust (all crates), from `rust/`:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace
cargo test -p codehop-core --test fixtures   # one test file
```

The extension, from `extension/` (runs against the committed WebAssembly
module):

```bash
node --test
```

The Android app (JDK 17, Android SDK, plus the Rust tools above):

```powershell
cd android
.\gradlew.bat testDebugUnitTest
.\gradlew.bat lintDebug testDebugUnitTest assembleDebug   # what CI runs
```

Every change to the decisions in `codehop-core` (extraction, sender check,
services, origin rules, policy) needs a test. For extraction bugs, add the
offending message (anonymized) to `shared/fixtures/extract-cases.json`. Each
case has an `id` (unique), the message `text`, the `expected` code (or `null`
when no code may be found), `originDomain` for WebOTP messages, and `tags`
(`de`, `en`, `webotp`, `finance`, `tan`, `false-positive`; see the file's
`about` field). `rust/crates/codehop-core/tests/fixtures.rs` runs every case,
and a test in `rust/crates/codehop-core/src/policy.rs` checks that cases
tagged `tan` are never auto-submitted.

The other shared test cases in `shared/fixtures/` work the same way:
`mailauth-cases.json` is run by `codehop-core` and by the extension's tests
against the WebAssembly module, `pairing-hosts.json` by `codehop-core`. A new
case must pass everywhere it is run.

The Android app, the extension and the Rust workspace (the companion) share
one version number. After a version change, check that all places agree:

```bash
node scripts/check-versions.js
```

All three components are in English with a German translation. Add or change
user-facing text in both languages: `android/app/src/main/res/values/` and
`values-de/`, `extension/_locales/en/` and `de/`, and the string table in
`rust/crates/codehop-companion/src/i18n/tables.rs`. The extension and companion tests fail when a key or
placeholder exists in only one language.

`PRIVACY.md` (linked from Google's OAuth consent screen) and `docs/privacy.md`
(the project website) carry the same text. Edit `PRIVACY.md`, then copy it over
and check:

```bash
node scripts/check-privacy.js --write
node scripts/check-privacy.js
```

ESLint checks the JavaScript in `extension/`, `scripts/` and the Rust crates'
Node tools with correctness rules only (no formatting rules). The generated
`extension/wasm/` glue is left out. It lives in `tools/lint`, so the
components gain no dependency. Run it from the repository root:

```bash
npm ci --prefix tools/lint
npx --prefix tools/lint eslint -c tools/lint/eslint.config.js .
```

Rules that still report findings in the current code are set to `warn` in
`tools/lint/eslint.config.js`; new code should not add warnings.

### Continuous integration

- **CI** runs the consistency checks (versions, `shared/services.json` and
  the fixtures, `sync-shared.js --check`, the privacy text), ESLint, the
  extension job on Windows (manifest and syntax checks, `node --test`, then
  `build-wasm.js --check` twice: the committed module must equal a fresh
  build, and a second build must give the same bytes) and the Android job
  (Rust 1.95.0 with cargo-ndk 4.1.2 and the pinned NDK; format, Clippy and
  tests of `codehop-android`, then lint, unit tests and a debug APK, and a
  check that the committed Kotlin bindings are current). The Android job
  skips its steps on pull requests that touch neither the app, its native
  library nor the shared files.
- **Rust** runs on Ubuntu and Windows with the current stable toolchain:
  `cargo fmt`, Clippy with `-D warnings`, `cargo test --workspace`, a
  `wasm32-unknown-unknown` build of `codehop-core`, and on Windows a release
  build of `codehop-companion.exe`, uploaded as an artifact.
- **CodeQL** analyses the workflows, JavaScript, Kotlin and Rust on pull
  requests, on main and weekly; **OpenSSF Scorecard** runs on main.

## Adding a service

Services live in `shared/services.json`. `codehop-core` embeds the file at
build time, so the companion, the extension and the Android app use the same
list. A service tells them which SMS senders and mail domains belong to it, and on which websites its
codes may be filled automatically. The full matching rules and the current
table are in [docs/services.md](docs/services.md).

```json
{
  "id": "example",
  "name": "Example",
  "smsSenders": ["Example", "EXMPL"],
  "keywords": ["example"],
  "domains": ["example.com", "example-login.com"],
  "mailDomains": ["example.com", "mail.example.com"]
}
```

| Field         | Meaning                                                                                   |
| ------------- | ----------------------------------------------------------------------------------------- |
| `id`          | Stable lowercase identifier. Never rename an existing one.                                |
| `name`        | Display name shown in the extension and on the phone.                                     |
| `smsSenders`  | Alphanumeric SMS sender IDs. Numeric short codes are ignored (they identify nothing).      |
| `keywords`    | Words that identify the service in message text, used when the sender is not conclusive. |
| `domains`     | **Registrable domains** (eTLD+1, no subdomains) where the code may be filled.             |
| `mailDomains` | Sender domains of the service's verification mails. Must pass DMARC/DKIM to be trusted.   |
| `noAuto`      | Optional. `true` = never auto-submit. Banks and payment providers get this by default.   |

Rules for a good entry:

- **Be precise with `domains`.** Each one widens where a code is trusted. List
  only domains the service really uses for sign-in. Use `example.com`, not
  `login.example.com`.
- **Avoid generic sender IDs.** If two services share a sender name, it is
  ignored for both. Prefer the exact ID that shows up on
  the phone.
- **Banks, brokers, crypto and payment providers** are never auto-submitted.
  Add the `id` to the `FINANCE` list in `rust/crates/codehop-core/src/services.rs` or set `"noAuto": true`.
- **Add a test** in the `tests` module of
  `rust/crates/codehop-core/src/services.rs` that resolves a sample message
  from the new service to its domain.

If you do not know the sender ID or mail domain, open a
[new service request](https://github.com/Henner4746/code-autofill/issues/new?template=new_service.yml)
instead.

Personal or private services that should not be upstreamed go into a
`services.local.json` for the companion (same format, an array of entries,
git-ignored, entries placed before the built-in ones). The companion reads the
first that exists of: `services.local.json` next to `codehop-companion.exe`,
then `%USERPROFILE%\.code-autofill\services.local.json` (or the folder named
by `CODE_AUTOFILL_HOME`). See [docs/services.md](docs/services.md).

## Coding conventions

**Rust**

- `cargo fmt` formatting and no Clippy warnings (`-D warnings`).
- No `unsafe` outside the narrow FFI and DPAPI layers; the workspace denies
  `unsafe_code` by default.
- `codehop-core` stays pure: no network, no file access, no clock reads (time
  is passed in), so it compiles unchanged for Windows, Android and WebAssembly.
- TLS through `rustls` only; no OpenSSL.
- No behaviour change without a fixture or test that shows it.
- No new dependencies without a good reason. Each one runs with access to
  your mail.

**JavaScript** (extension and repository scripts)

- CommonJS (`require` / `module.exports`) and `'use strict';` in every file.
- Node built-ins with the `node:` prefix (`require('node:fs')`).
- Cross-platform paths: `path.join()`, `os.homedir()`.
- Never use `child_process` with `shell: true` on untrusted input.
- The extension has no JavaScript build step and no npm dependencies; its only
  generated part is `extension/wasm/`. Keep it that way.

**Security-sensitive invariants.** Do not weaken these without discussion in
an issue first:

- Codes are never written to disk or logged in full.
- Auto-fill + submit only when the code's origin matches the top-level page.
- Unauthenticated mail senders, spam folder and TAN/payment context never
  auto-submit.
- The extension token is accepted only from loopback with a
  `chrome-extension://` origin.
- Mail scopes stay read-only (`gmail.readonly`, `Mail.Read`, IMAP `EXAMINE`).
- No third-party server: the app and the extension talk only to Google and
  Microsoft, the companion only to the mail providers you configure.

**Kotlin:** official Kotlin style, 4-space indentation.

## Commits and pull requests

Use [Conventional Commits](https://www.conventionalcommits.org/):

```text
feat(services): add Example
fix(extract): ignore parcel tracking numbers
docs: explain Tailscale setup
refactor(extension): split field detection
```

- One logical change per pull request. Fill in the PR template.
- Update `CHANGELOG.md` under *Unreleased* for user-visible changes.
- Include screenshots for UI changes.

### Never commit secrets

No tokens, app passwords, MSAL caches, `config.json`, real phone numbers or
real email addresses, not even in tests. Use placeholders such as
`user@example.com`, `+49 000 0000000` and `<token>`. Anonymize sample SMS and
mail text before you paste it into an issue or test. If you committed a
secret by accident, rotate it first: clear the value in
`%USERPROFILE%\.code-autofill\config.json` (a fresh token is generated on the
next start), revoke app passwords at the provider, then tell us.

## Reporting security issues

Please do **not** open a public issue. See [SECURITY.md](SECURITY.md).

## Code of conduct

This project follows the [Code of Conduct](CODE_OF_CONDUCT.md).
