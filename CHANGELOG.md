# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

Planned as 1.2.0 (Android versionCode 3) for the Android app, the Chrome
extension and the companion. Version 1.1.0 (versionCode 2) existed only in the
source and was never released.

### Added

- **Direct sign-in with Google and Microsoft** in the Android app and the
  Chrome extension (e339956). The companion is now optional.
  - Android app: OAuth 2.0 with PKCE in the browser through AppAuth, without
    Google Play Services. Tokens are encrypted with AES-256-GCM under a key
    held in the Android Keystore. The app reads Gmail (`gmail.readonly`) and
    Outlook.com (`Mail.Read`) directly: every 15 s while the screen is on,
    every 3 s for 3 minutes when the app or a code field opens. Code
    extraction is a Kotlin port that shares the companion's test cases.
    Pairing with the PC moved under *Advanced*.
  - Chrome extension: fixed extension ID through a public key in the
    manifest. Sign-in through `chrome.identity` (Google implicit flow,
    Microsoft authorization code with PKCE). Mail is checked when a page shows
    a code field, with the same decision rules as the companion (DMARC/DKIM,
    spam, finance services, TAN context).
  - Public OAuth clients: Google project "Codehop" (Android client bound to
    the package and the release signing key, web client for the extension)
    and Microsoft Entra app "Codehop" for personal accounts. Own client IDs
    can be entered under *Advanced* and take precedence. Google has not yet
    verified the app for `gmail.readonly`, so Google shows an unverified-app
    warning and limits the number of accounts until it has.
- Android: pairing links show the target and ask for confirmation, and only
  accept loopback, LAN, Tailscale or local host names; tokens shorter than
  16 characters are rejected.
- Extension: recent codes survive service-worker restarts through
  `chrome.storage.session` only (memory, 10 minutes).
- `scripts/check-versions.js` compares the versions of the Android app, the
  extension, the companion, the F-Droid metadata and the fastlane changelogs.
  CI runs it in a new job.
- Companion: shared test fixtures with 49 extraction cases and 22 mail
  authentication cases.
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
- ESLint with correctness rules only, kept in `tools/lint` (pinned eslint,
  @eslint/js and globals with a lock file) so the components gain no
  dependency. CI runs it in a new job.
- `scripts/check-privacy.js` keeps `PRIVACY.md` and `docs/privacy.md`
  identical; CI runs it in the consistency job.
- Release workflow `.github/workflows/release.yml` for tags `v*`: refuses a
  tag that disagrees with the versions in the source, builds the APK (signed
  when the signing secrets are set, otherwise `codehop-<version>-unsigned.apk`)
  and checks its certificate against the key pinned for F-Droid, packs
  `codehop-chrome-extension-<version>.zip` and `codehop-companion-<version>.zip`
  reproducibly, writes `SHA256SUMS.txt`, adds build provenance attestations
  and saves a draft release. `scripts/check-versions.js` gained
  `--expect <version>` for this.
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
  "how it works" screenshot no longer says the companion is required.
- Companion: `npm run autostart` migrates the old "Code Autofill" scheduled
  task and firewall rule to "Codehop". It is idempotent and supports
  `-WhatIf`.
- Android: SMS codes are detected on the device and shown immediately. Only
  SMS that contain a code are forwarded to a paired PC.
- Android: code notifications hide the digits on the lock screen and copy on
  tap. Copied codes are marked as sensitive and cleared from the clipboard
  when they expire.
- Extension: system notifications are cleared when a code is used or
  expires, and are masked for spam, unverified and non-auto-submit codes.
  Mail checks keep running until the code for the open site has arrived.
- Companion: the most specific service entry wins (for example
  `aws.amazon.com`); look-alike domains match no service.
- Android: lint runs with a baseline for existing warnings; new findings fail
  the build.
- Documentation describes what ships: two install paths ("Phone only: sign in
  with Google or Microsoft" and "Add your PC"), the companion as optional,
  direct sign-in in every setup guide, the reason the app stays at target API
  level 36 on Android 17, and an exact statement instead of "no account".
  Store descriptions and the F-Droid draft (1.2.0, `NonFreeNet` declared for
  the optional mail sign-in) are updated.
- Status and result messages in the setup wizard, the extension and the
  Android app use plain text instead of symbols. The copy control in the
  extension popup is labeled with text.
- Documentation, README and store graphics rewritten without emoji or
  pictographic symbols.
- Privacy policy: names every scope (`gmail.readonly`, `Mail.Read`,
  `offline_access`, `openid`, `email`), adds the Chrome Web Store data-use
  disclosure, a fuller German section and private contact through GitHub
  security advisories. The same text is in the README and on the website;
  `PRIVACY.md` stays at its address.

### Fixed

- Companion: TAN and transfer wording is also detected in words that start
  with an umlaut.
- Companion: `Authentication-Results` is parsed token by token, so
  sender-controlled text in comments or addresses can no longer pose as
  `dmarc=pass`.
- Companion: codes cannot outlive 10 minutes even when the phone clock is
  ahead; the duplicate list is hashed and expires with the code.
- Companion: requests from other web pages are refused with HTTP 403, also
  for WebSocket connections, and an empty token never matches.
- Companion: international phone numbers are no longer read as codes.

### Security

- The fixes above to mail verification, pairing links and the companion's
  origin checks close ways in which a crafted mail header, a web page or a
  link from another app could get a code accepted or redirected.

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

[Unreleased]: https://github.com/Henner4746/code-autofill/compare/v1.0.0...HEAD
[1.0.0]: https://github.com/Henner4746/code-autofill/releases/tag/v1.0.0
