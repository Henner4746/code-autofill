# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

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
  accounts, adaptive polling (20 s idle, 3 s burst while an OTP field is open).
- Mail sender verification via DMARC/DKIM in the topmost
  `Authentication-Results` header.
- Safety rules: banking, payment and TAN codes are never auto-submitted;
  spam-folder codes are suggestions only.
- In-memory code store with 10-minute expiry. Codes are never written to disk.
- DPAPI-encrypted secrets on Windows.
- Interactive setup (`npm run setup [-- gmail|outlook|phone|tokens]`) and
  Task Scheduler autostart (`npm run autostart`).
- Optional HMAC-SHA256 signature (`X-Signature`) for third-party SMS forwarders.

**Chrome extension** (`extension/`, Manifest V3)

- OTP field detection, including split single-digit inputs and shadow DOM.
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

[Unreleased]: https://github.com/Henner4746/code-autofill/compare/v1.0.0...HEAD
[1.0.0]: https://github.com/Henner4746/code-autofill/releases/tag/v1.0.0
