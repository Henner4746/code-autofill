# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Changed

- Status and result messages in the setup wizard, the extension and the
  Android app use plain text instead of symbols. The copy control in the
  extension popup is labeled with text.
- Documentation, README and store graphics rewritten without emoji or
  pictographic symbols.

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
