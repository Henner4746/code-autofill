# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [2.0.0] - Unreleased

All logic of the Android app (versionCode 4), the Chrome extension and the
companion now lives in one Rust implementation. Kotlin and JavaScript remain
only where the platform requires them. Architecture:
[docs/maintainers/rust.md](docs/maintainers/rust.md).

### Added

- **One Rust implementation of the rules** (`rust/crates/codehop-core`):
  code extraction, the sender check, the service list, origin binding, the
  trust policy, mail normalisation for Gmail, Microsoft Graph and RFC 822,
  the polling schedule, the code store and the pairing rules. Before 2.0 the
  same rules existed three times (companion JavaScript, extension JavaScript,
  Android Kotlin). `codehop-core` gave the same results as all three on every
  shared fixture and on 100,000 generated inputs before they were removed.
- **Companion as a single executable**, `codehop-companion.exe` (about 3 MB),
  without Node.js. It reads the existing configuration
  (`%USERPROFILE%\.code-autofill\config.json`), the DPAPI-encrypted Gmail app
  password and the Outlook sign-in of the 1.x companion, so no new setup or
  sign-in is needed. Same HTTP and WebSocket API on port 47823, same English
  and German messages. Gmail over IMAP IDLE uses a small built-in IMAP client;
  TLS is rustls throughout.
- Companion: `codehop-companion autostart install` registers the Task
  Scheduler task "Codehop", which runs `codehop-companion.exe run --log`
  hidden at every Windows sign-in and restarts it after a crash. It replaces
  a "Codehop" task that still starts the Node.js companion and the older
  "Code Autofill" task. With `run --log` the companion writes
  `companion.log` in its data folder and moves it to `companion.log.1` above
  5 MB. `autostart remove` removes the task; `--what-if` shows what either
  would change.
- Extension: **decisions through WebAssembly**. The service worker loads
  `extension/wasm/`, built from `rust/crates/codehop-wasm`, and asks
  `codehop-core` for every decision. The module is committed, so the
  extension still loads unpacked without a Rust toolchain; its build is
  reproducible on Windows and checked in CI and in the release.
- Android: the app's decisions, the Gmail and Microsoft Graph clients, the
  PC client and the polling loops run in `rust/crates/codehop-android`
  (`libcodehop_android.so` for arm64-v8a, armeabi-v7a and x86_64), called
  through UniFFI bindings and JNA. Kotlin keeps the user interface,
  notifications, the autofill service, the Quick Settings tile, the SMS
  receiver, the foreground service, AppAuth sign-in and the Keystore token
  store.
- **Full Public Suffix List**, private section included, in all three
  components. The extension and the Android app used a two-level excerpt
  before; the companion, the extension and the app now find the same
  registrable domain for every host.
- Releases: **signed update manifest**. A release carries `update.json`
  (version, file names, sizes and SHA-256 of the companion and the signed
  APK) and `update.json.sig`, an Ed25519 signature made with the secret
  `CODEHOP_UPDATE_SIGNING_KEY`. `codehop-core` checks both (`update` module)
  for the coming automatic updates of the companion and the GitHub APK; the
  maintainer tool `rust/crates/codehop-release` makes the key and the
  manifest. See [docs/maintainers/releasing.md](docs/maintainers/releasing.md#update-signing-key).
- Companion: **silent automatic updates** from the latest published GitHub
  release. A few minutes after start and then once a day it asks
  `api.github.com` for the latest release (no token; only the version in the
  User-Agent), checks the Ed25519 signature of `update.json` against the keys
  built into the program, downloads `codehop-companion.exe` next to the
  running one and keeps it only if size and SHA-256 match. It never installs
  while a code is waiting. It then swaps the files, restarts itself with the
  same arguments and checks that the new version answers on its port within
  30 seconds; otherwise it puts the previous version back. Turn it off with
  `"autoUpdate": false` in `config.json`. `codehop-companion update` checks
  and installs now (`--check` only reports), `doctor` shows the update state,
  and `GET /health` reports the `version`. A program in a folder without
  write access (for example `C:\Program Files`) is not updated.
- Android: **updates of the APK from GitHub**. About an hour after an
  install or update and then once a day (JobScheduler: unmetered network
  preferred, every three days on any network when no check succeeded, not on
  low battery) the app asks `api.github.com` for the latest release, checks
  the signature of `update.json`, requires a newer version and a higher
  `versionCode`, and downloads the APK into its cache, kept only if size and
  SHA-256 match. The notification **Codehop X.Y.Z is ready** (channel
  *Updates*) installs it with one tap through a PackageInstaller session,
  after asking once for "Install unknown apps"; Android checks the signing
  certificate itself. **Advanced > Updates** shows the version, the last
  check and its result, with **Check for updates** and the switch **Check for
  updates automatically**. Only the APK signed with the release key has the
  updater: F-Droid builds (the recipe builds with `-Pcodehop.updater=false`,
  which also drops the `REQUEST_INSTALL_PACKAGES` permission) and debug builds
  do not.

### Changed

- Extension: **page views are decided in the service worker** (security).
  The content script no longer carries origin rules. Every code the worker
  hands to a page carries a `view` (match, foreign, masked display,
  auto-fill, auto-submit, deadline) decided for the tab's top-level address
  as Chrome reports it, so neither the page nor an embedded frame can
  influence it. **Fill on this page** sends only the code id, and the frame
  receives the code only if it belongs to the tab's page. The manifest's
  extension pages CSP adds `'wasm-unsafe-eval'`, which MV3 needs to
  instantiate WebAssembly; permissions and the extension ID are unchanged.
- Companion: **command names**. `npm start` is now `codehop-companion`,
  `npm run setup [-- gmail|outlook|phone|tokens]` is
  `codehop-companion setup [gmail|outlook|phone|tokens]`, `npm run doctor` is
  `codehop-companion doctor`, `npm run autostart` is
  `codehop-companion autostart install` and `npm run autostart -- -Remove` is
  `codehop-companion autostart remove`. `codehop-companion --version` prints
  the version, and `doctor` reports it instead of the Node.js version.
- Companion: the Outlook sign-in during setup is a browser sign-in
  (authorization code with PKCE and a loopback redirect) instead of a device
  code. A new sign-in needs the redirect URI `http://localhost` under
  "Mobile and desktop applications" in your own Entra app registration; see
  [docs/setup-outlook.md](docs/setup-outlook.md). An existing sign-in keeps
  working.
- Companion: `services.local.json` is read from the folder of
  `codehop-companion.exe`, else from the data folder
  (`%USERPROFILE%\.code-autofill`).
- The service list and the shared test cases moved to `shared/services.json`
  and `shared/fixtures/`; `codehop-core` embeds the list at build time.
- Releases: the companion is published as `codehop-companion.exe`
  (x86_64-pc-windows-msvc) instead of a ZIP, covered by `SHA256SUMS.txt` and
  the build provenance attestation. Building the Android app needs Rust
  1.95.0 with the Android targets, cargo-ndk 4.1.2 and NDK 28.2.13676358;
  see the [codehop-android README](rust/crates/codehop-android/README.md).
- **Sizes.** The extension ZIP grows from about 77 KB to about 247 KB (the
  WebAssembly module). The release APK grows from about 0.9 MB to about
  4.5 MB, as it carries the native library for three ABIs.
- **Android background cost**, measured with
  `android/tools/measure-startup.ps1` on an API 37 emulator, before and
  after: with the screen on, wake-ups fell from 11.4 to 5 a minute and CPU
  time from 4.4 to 2.1 ms a minute; with the screen off, wake-ups fell from
  4.2 to 3.3 a minute while CPU time rose from 0.7 to 1.5 ms a minute. Cold
  start: 503.5 to 490 ms (median of 10). Memory after start rose from 22.9
  to 26.0 MB (PSS).

### Fixed

- Companion, Gmail over IMAP: porting the 1.x tests showed four kinds of
  mail that the new reader first read differently; they are read as in 1.x:
  Shift_JIS and other multi-byte charsets are decoded, inline forwarded mails
  (`message/rfc822`) are read with their header lines,
  `format=flowed` text is unwrapped as RFC 3676 describes, and an inline
  HTML part next to the text part in `multipart/mixed` is converted and
  added.

### Removed

- The Node.js companion (`companion/`), its npm dependencies, benchmark and
  PowerShell autostart scripts. `codehop-companion.exe` replaces it.
- Extension: `lib/extract.js`, `lib/mailauth.js`, `lib/services.json`,
  `lib/pipeline.js`, `lib/burst.js` and `lib/origin.js`, now in
  `codehop-core`.
- Android: the Kotlin `Extract`, `MailAuth`, `Policy`, `Services`,
  `Pairing`, `PollSchedule`, `Bookkeeping`, `Api` and `MailClients`, now in
  `codehop-core` and `codehop-android`.

## [1.2.0] - Unreleased

The first release as **Codehop**, for the Android app (versionCode 3), the
Chrome extension and the companion. Version 1.1.0 (versionCode 2) existed only
in the source and was never released, so its changes are listed here.

### Added

- **Direct sign-in with Google and Microsoft** in the Android app and the
  Chrome extension. The companion is now optional.
  - Android app: OAuth 2.0 with PKCE in the browser through AppAuth, without
    Google Play Services. Tokens are encrypted with AES-256-GCM under a key
    held in the Android Keystore. The app reads Gmail (`gmail.readonly`) and
    Outlook.com (`Mail.Read`) directly. Code extraction is a Kotlin port that
    shares the companion's test cases. Pairing with the PC moved under
    *Advanced*.
  - Chrome extension: fixed extension ID through a public key in the
    manifest. Sign-in through `chrome.identity` (Google implicit flow,
    Microsoft authorization code with PKCE). Mail is checked when a page shows
    a code field, with the same decision rules as the companion.
  - Public OAuth clients: Google project "Codehop" (Android client bound to
    the package and the release signing key, web client for the extension)
    and Microsoft Entra app "Codehop" for personal accounts. Own client IDs
    can be entered under *Advanced* and take precedence. Google has not yet
    verified the app for `gmail.readonly`, so Google shows an unverified-app
    warning and limits the number of accounts until it has.
- Android: **Material You main screen** with dynamic color on Android 12 and
  later and a dark theme, built from XML layouts without new dependencies.
  The newest code is shown large and grouped, with service, source, age,
  trust label, expiry bar and one *Copy code* button; earlier codes are
  listed below. A setup checklist collapses to *All set*; accounts show their
  state as icon and word (*Watching*, *Sign in again*, *Error, retrying*);
  *Advanced* shows the live PC status; a *Privacy* row shows the privacy
  statement. TalkBack reads codes digit by digit, no state is shown by color
  alone, touch targets are at least 48 dp and layouts wrap at 200 % font
  size. Screenshots are in `assets/screenshots/`.
- Android: **Quick Settings tile**. It shows the newest trusted, unused code
  as service and age, never the digits. A tap copies it as a sensitive clip
  that is cleared at expiry and starts a mail check; without a code it
  offers *Tap to check mail*.
- Android: **Send test code** in the setup checklist shows the dummy code
  `000 000` as a notification, in the keyboard strip and on the tile. It
  never leaves the phone.
- **Used state across devices.** The companion accepts
  `POST /api/codes/{id}/used` (idempotent; `404 code_not_found` for unknown
  ids) and broadcasts `{"type":"used","id":...}` over WebSocket and long-poll.
  The extension reports codes it fills or copies and greys out codes used
  elsewhere; the Android app reports PC codes it copies, greys out codes used
  on another device, removes their notification and clears the clipboard.
  Older clients keep working: the legacy `POST /api/used` and WebSocket
  message are still accepted.
- Extension: **English by default with a German translation** through
  `chrome.i18n` (`_locales/en`, `_locales/de`) for the suggestion bar, the
  popup, the options, sign-in errors and notifications; tests check key and
  placeholder parity, unused keys and stray German text.
- Extension: **dark mode** for the popup and the options; all text pairs have
  a contrast of at least 4.5:1. Icons in 16, 32, 48 and 128 px rendered from
  the logo, with a simplified 16 px icon.
- Extension: **popup** with codes as buttons, grouped digits and a countdown;
  **Fill on this page** for a code that belongs to the active tab; foreign
  codes stay masked until revealed; used codes are greyed out.
- Extension: per-site **Don't auto-submit on this site**, offered after an
  automatic submit and in the popup, keyed on the tab's real address and
  editable in the options.
- Extension: the suggestion bar is a `role="toolbar"` with arrow-key
  navigation, Escape and live announcements for confirmations and toasts.
- Extension: the options show the OAuth redirect URI with a *Copy* button and
  hints for Brave and Microsoft Edge; both were smoke-tested along with
  Chromium.
- Extension: recent codes survive service-worker restarts through
  `chrome.storage.session` only (memory, 10 minutes).
- Companion: **English by default with a German locale** in a
  dependency-free string table; `CODEHOP_LANG` overrides the system locale.
  Setup prompts, logs and status texts are localized.
- Companion: **`npm run doctor`**, a read-only self-check of Node.js, the
  configuration, tokens, DPAPI secrets, Gmail and Outlook reachability, the
  port, the autostart task and the firewall rule. It prints OK, WARN or FAIL
  lines with fix hints in English and German, exits 1 on a failure and
  changes nothing.
- Companion: every error reply is `{"error", "message"}` with a stable
  snake_case code and an unchanged HTTP status, documented in
  [docs/api.md](docs/api.md).
- Companion: a pairing module that mirrors the Android app's rules, with a
  shared fixture of 22 allowed and 49 refused links, checked against the
  companion and a Java port of the app's `Pairing.kt`.
- Shared test fixtures with 48 extraction cases and 22 mail authentication
  cases, run by the companion and the Android app; the extension runs the
  mail authentication cases too.
- Release workflow `.github/workflows/release.yml` for tags `v*`: refuses a
  tag that disagrees with the versions in the source, builds the APK (signed
  when the signing secrets are set, otherwise `codehop-<version>-unsigned.apk`)
  and checks its certificate against the key pinned for F-Droid, packs
  `codehop-chrome-extension-<version>.zip` and `codehop-companion-<version>.zip`
  reproducibly, writes `SHA256SUMS.txt`, adds build provenance attestations
  and saves a draft release. `scripts/check-versions.js` gained
  `--expect <version>` for this.
- CI runs every check: Android `lintDebug`, unit tests and a debug build with
  report artifacts on failure and Gradle wrapper validation; companion tests
  with coverage; extension tests; one consistency job for versions, shared
  files and the privacy policy; ESLint. CodeQL covers Actions, JavaScript and
  Kotlin, and an OpenSSF Scorecard badge is in the README. Release notes are
  grouped by `.github/release.yml`.
- `scripts/check-versions.js` compares the versions of the Android app, the
  extension, the companion, the F-Droid metadata and the fastlane changelogs.
- `scripts/check-privacy.js` keeps `PRIVACY.md` and `docs/privacy.md`
  identical.
- ESLint with correctness rules only, kept in `tools/lint` (pinned eslint,
  @eslint/js and globals with a lock file) so the components gain no
  dependency.
- Project website from `docs/` for GitHub Pages (default theme, no build
  dependencies): home page with screenshots, both install paths, a privacy
  summary and links to the guides.
- Guide [docs/own-oauth-client.md](docs/own-oauth-client.md): your own Google
  project (Personal mode without the unverified-app warning and user cap, or
  External "In production"), Android and web clients, a Microsoft app
  registration with both redirect URIs, and where to enter the IDs under
  *Advanced*.
- README "How it compares" table with sources: Apple Security Code AutoFill,
  Google Messages and Chrome WebOTP, Chrome's experimental Gmail OTP flag,
  password managers, Copy SMS Code, 2FHey and MessAuto.
- Maintainer guides [docs/maintainers/releasing.md](docs/maintainers/releasing.md)
  (version bump, signing secrets, tagging, verifying checksums and
  attestations) and [docs/maintainers/distribution.md](docs/maintainers/distribution.md)
  (store channels, formerly the internal memo `store/STORES.md`).

### Changed

- **Renamed to Codehop** (display name only; package ID unchanged). Store
  titles read "Codehop: 2FA Code Autofill". The application ID
  `click.henrik.codeautofill`, the extension ID, the OAuth redirect URIs, the
  pairing scheme `codeautofill://`, the data folder `%USERPROFILE%\.code-autofill`
  and the autofill service class stay the same, so existing installs and
  settings keep working.
- Release assets are named `codehop-*`; the F-Droid metadata expects
  `codehop-<version>.apk` from 1.2.0 on (1.0.0 keeps its old asset URL).
- Brand assets show the Codehop wordmark: logo, social preview, demo and
  keyboard images, store feature graphic and phone screenshots. The store
  "how it works" screenshot no longer says the companion is required, and
  store screenshot 2 shows the real Material You main screen.
- Companion: `npm run autostart` migrates the old "Code Autofill" scheduled
  task and firewall rule to "Codehop". It is idempotent and supports
  `-WhatIf`.
- Companion: `npm run setup -- phone` offers only private LAN and Tailscale
  addresses (home network first) and explains what to do instead of building
  a pairing link the app would refuse.
- Companion: a stored code keeps only the code, sender, service and a finance
  flag; the `preview` field is gone. The Android app reads the finance flag.
- Companion: the most specific service entry wins (for example
  `aws.amazon.com`); look-alike domains match no service.
- Android: mail is polled every 3 seconds for 2 minutes when a code is
  expected (a code field asks for autofill, the app, its notification or the
  tile is opened), every 20 seconds while the screen is on, and not at all
  while it is off. Gmail uses `history.list` with a fallback, and the
  background service stops when idle.
- Android: an expired or revoked sign-in pauses only that account and asks
  once to sign in again, after one forced token refresh. Sign-in state is
  saved only when it changes; sign-out is final and revokes the Google token.
- Android: SMS codes are detected on the device and shown immediately. Only
  SMS that contain a code are forwarded to a paired PC.
- Android: the restricted-settings helper appears only after the SMS
  permission was denied or blocked; own client IDs are saved as you type;
  error messages show the companion's error code.
- Android: the service list is copied from `companion/src/services.json` at
  build time.
- Android: lint runs with a baseline for existing warnings; new findings fail
  the build.
- Extension: system notifications are cleared when a code is used or
  expires, and are masked for spam, unverified and non-auto-submit codes.
  Mail checks keep running until the code for the open site has arrived.
- Extension: *Sign in again* appears only for revoked or expired sign-ins,
  not when offline or on a server error; the badge is tracked per provider.
  Page rescans are throttled and ignore class and style changes.
- Extension: the auto-fill rules (registrable domain, foreign-code masking,
  finance and TAN guards) live in the tested module `lib/origin.js`; public
  suffixes, `localhost` and IP addresses never match a service.
- Documentation describes what ships: two install paths ("Phone only: sign in
  with Google or Microsoft" and "Add your PC"), the companion as optional,
  direct sign-in in every setup guide, the Quick Settings tile, the test code,
  `npm run doctor`, the reason the app stays at target API level 36 on
  Android 17, and an exact statement instead of "no account". The setup
  guides quote the companion's English prompts. Store descriptions and the
  F-Droid draft (1.2.0, `NonFreeNet` declared for the optional mail sign-in)
  are updated.
- Status and result messages in the setup wizard, the extension and the
  Android app use plain text instead of symbols. Documentation, README and
  store graphics are written without emoji or pictographic symbols.
- Privacy policy: names every scope (`gmail.readonly`, `Mail.Read`,
  `offline_access`, `openid`, `email`), adds the Chrome Web Store data-use
  disclosure, a fuller German section, private contact through GitHub
  security advisories, the used-state exchange between paired devices and
  the extension's list of sites without automatic submit. The same summary is
  in the README and on the website, and the Android app shows a matching
  statement; `PRIVACY.md` stays at its address.
- CI: all third-party actions are pinned to full commit SHAs, workflows use
  least-privilege permissions and do not persist checkout credentials.
- **Performance and battery.** Measured before and after on an emulator and
  the benchmarks in `companion/bench`:
  - Android: background wake-ups while paired fell from about 50 to about
    10 per minute with the screen on; the main screen with no code shown
    wakes its main thread 9 instead of 178 times a minute; SMS are handled
    off the main thread; the PC link returns 0.7 s after the network does
    (was up to 14 s); the release APK is about 13 % smaller.
  - Companion: start-up 87 to 70 ms; long-poll answers on the next event
    loop turn (61.5 to 0.6 ms); a Gmail mail with a 5 MB attachment is read in
    71 instead of 1216 ms by fetching only its text parts; an Outlook poll
    with nothing new moves 5.7 instead of 124 KB.
  - Extension: on a page with many fast-changing fields the content script
    used 60 instead of 1616 ms of CPU; pages built from web components
    rescan only open shadow roots (up to 93 % less blocking time); the
    service worker wakes about once a day instead of 120 times an hour while
    idle, and no longer keeps waking for a tab that navigated away from its
    code field; icons are 20 % smaller.
- Code comments in all three components are in English.

### Fixed

- Extension: Google sign-in failed with `Error 400` because a nonce was sent
  with `response_type=token`; the parameter is removed.
- Companion: TAN and transfer wording is also detected in words that start
  with an umlaut.
- Companion: codes cannot outlive 10 minutes even when the phone clock is
  ahead; the duplicate list is hashed and expires with the code.
- Companion, Android app: international phone numbers are no longer read as
  codes.
- Companion: request bodies over the limit are answered with `413 too_large`
  instead of `500`.
- Companion: a request target that does not parse, or a WebSocket message
  over 16 KB, no longer ends the process; a port already in use gives one
  clear line instead of a stack trace; `npm run doctor` no longer hangs on an
  IMAP server that closes without a greeting; a `services.local.json` that is
  not a list is ignored with a warning instead of stopping the start.
- Android app: a failed file rename no longer keeps an outdated sign-in
  token on disk; a sign-in that cannot be stored is reported instead of
  crashing the app.
- Companion: a Gmail mail of 64 KB or more whose text could not be loaded
  (connection reset) was skipped for good; it is now read again, up to
  three times, before the mails after it, also after a slow reconnect;
  the catch-up after a (re)connect uses the same retries.
- Companion, Android app: a code whose mail reached the companion seconds
  after its own receive time could be missed by the phone's long poll.
  `/api/wait` accepts `after`, the `now` of the previous answer, compared
  with the time the code reached the companion; the app sends it together
  with the older `since`, so old and new versions work with each other.
- Companion: unusable entries in `services.local.json` (no `id` or `name`,
  a list field that is not a list) are skipped with a warning.
- Android app: after a restart, a mail code read in the last few minutes is
  no longer offered a second time; a network lost while the service starts
  is noticed; a token file interrupted by a crash falls back to its
  complete temporary copy.
- Extension: a code field inside a web component that attaches its shadow
  root after it was inserted is found again without a focus, and *Fill on
  this page* reaches into open shadow roots; codes are sent to the frame's
  current document, so a navigation during sending no longer drops it.
- Android app: used codes keep a readable contrast; at 200 % font size the
  caution hint stays aligned and the client-ID fields are no longer cut off.
- Extension: with three or more codes the suggestion bar scrolls and keeps
  its close button reachable; used codes in the popup keep a readable
  contrast; the empty popup says where to sign in; the options page no
  longer splits commands mid-word and announces status changes to screen
  readers.

### Security

- **Pairing lockdown.** The Android app shows the target of a pairing link and
  asks for confirmation, and accepts only loopback, private LAN, Tailscale
  and local host names over http(s), without user info, query or fragment,
  with a token of at least 16 characters. The companion builds only links
  the app accepts. A link from a web page or another app can no longer
  redirect SMS codes.
- **Lock-screen privacy.** Code notifications hide the digits on the lock
  screen and copy on tap. The Quick Settings tile never shows digits.
- **Sensitive clipboard.** Copied codes are marked as sensitive, so Android
  hides them in clipboard previews, and are cleared from the clipboard when
  they expire or are used on another device.
- **Trust parity on Android.** The app uses the same hardened
  `Authentication-Results` parser as the companion (`MailAuth.kt`, Outlook
  headers through `internetMessageHeaders`) and the same policy: only
  trusted, non-finance, non-TAN codes are copied automatically, shown as
  heads-up notifications and offered above the keyboard. Spam, unverified
  and bank or payment codes appear silently with a label on a *Codes to
  check* channel. The Android tests run the shared extraction and mail
  authentication cases.
- **Mail sender verification.** `Authentication-Results` is parsed token by
  token, so sender-controlled text in comments or addresses can no longer
  pose as `dmarc=pass`. The extension's `lib/mailauth.js` is generated from
  the companion's and closes the same two spoofs.
- **Companion origin checks.** Requests from other web pages are refused with
  HTTP 403, also for WebSocket connections, and an empty token never
  matches.
- **SMS relay hardening.** `POST /api/sms` requires the phone token, accepts
  at most 4 KB (`413 too_large`) and 30 requests per minute per token
  (`429 rate_limited` with `Retry-After`). The SMS text is discarded right
  after extraction.
- **No codes or message text in logs.** The companion logs a code as its
  first two characters plus a fixed mask and never logs subjects, SMS or mail
  bodies; error logs print messages only.
- **Finance codes on the PC.** Codes the companion marks as finance are never
  auto-filled by the extension.
- **Supply chain.** Pinned actions, CodeQL, OpenSSF Scorecard, and release
  artifacts with checksums, build provenance attestations and a check of the
  APK signing certificate.

## [1.0.0] - 2026-12-03

First public release.

### Added

**Companion service** (`companion/`, Node.js 22+)

- Local HTTP + WebSocket server on port `47823` with token authentication.
  Extension token accepted only from loopback with a `chrome-extension://`
  origin; separate phone token for LAN access.
- Code extraction for SMS and mail: WebOTP format (`@domain #code`),
  multi-language keyword heuristics, alphanumeric codes, and filters against
  amounts, dates, times, phone numbers and order numbers.
- Service table with 78 services mapping SMS sender IDs and mail domains to
  login domains. Local additions via `services.local.json`.
- Gmail source: IMAP IDLE with app password, All Mail and Spam, read-only.
- Outlook.com source: Microsoft Graph with device-code login for personal
  accounts, adaptive polling (20 s idle, 3 s burst while a code field is open).
- Mail sender verification via DMARC/DKIM in the topmost
  `Authentication-Results` header.
- Safety rules: banking, payment and TAN codes are never auto-submitted;
  spam-folder codes are suggestions only.
- In-memory code store with 10-minute expiry. Codes are never written to disk.
- DPAPI-encrypted secrets on Windows.
- Interactive setup (`npm run setup [-- gmail|outlook|phone|tokens]`) and
  Task Scheduler autostart (`npm run autostart`). The scheduled task runs the
  companion in a hidden PowerShell window and writes `companion.log` as UTF-8.
- Optional HMAC-SHA256 signature (`X-Signature`) for third-party SMS forwarders.

**Chrome extension** (`extension/`, Manifest V3)

- Code field detection, including split single-digit inputs and shadow DOM.
- Framework-safe filling (React, Vue, Angular) and auto-submit with button
  heuristics.
- Suggestion bar styled like a mobile keyboard strip, rendered in a closed
  shadow root.
- Anti-phishing: codes for a different service than the top-level page are
  masked and need two clicks.
- Popup with recent codes (click to copy) and options page.

**Android app** (`android/`, minSdk 30)

- SMS forwarding to the companion and long-polling for mail codes.
- Fresh codes on the clipboard for Gboard suggestions, optional Autofill
  service with inline keyboard suggestions, notification with copy action.
- Pairing via `adb` deep link (`npm run setup -- phone`); works off-LAN with
  Tailscale.
- User interface in English and German. English is the default; German is
  used when the device language is German.
- Adaptive launcher icon based on `assets/logo.svg`, with a monochrome layer
  for themed icons and a matching notification icon.
- Optional release signing: release builds are signed with the key described
  in `~/.code-autofill/signing/keystore.properties` (or the file passed with
  `-PsigningProps=<path>`). Without that file, for example in CI or on
  F-Droid, the release build is unsigned.

[1.2.0]: https://github.com/Henner4746/code-autofill/compare/v1.0.0...HEAD
[1.0.0]: https://github.com/Henner4746/code-autofill/releases/tag/v1.0.0
