# Contributing to Codehop

Thank you for contributing. The most valuable contributions are usually
small: a missing service, a code format the extractor gets wrong, or a login
page where the one-time code field is not detected. This guide covers the
path from clone to pull request.

Questions about setup or usage belong in
[Discussions](https://github.com/Henner4746/code-autofill/discussions); see
[SUPPORT.md](.github/SUPPORT.md).

## Repository layout

| Path                  | Contents                                                                     |
| --------------------- | ---------------------------------------------------------------------------- |
| `android/`            | Kotlin app: SMS codes, Gmail and Outlook after sign-in, keyboard suggestions |
| `extension/`          | Chrome MV3 extension: sign-in, code field detection, fill and submit          |
| `companion/`          | Optional Node.js service: SMS from the phone, Gmail IMAP, Outlook, local API  |
| `docs/`               | Architecture, setup and troubleshooting guides; also the GitHub Pages site    |
| `scripts/`            | Repository checks, for example `check-versions.js`                           |
| `tools/lint/`         | ESLint setup for all JavaScript; its only dependencies live here             |
| `store/`, `fastlane/` | Store listings and submission notes for the Android app                      |

## Development setup

**Requirements:** Node.js 22 or newer, Chrome 116 or newer. Windows 11 is the
primary platform (secrets are encrypted with DPAPI); extraction and service
matching are platform-independent and run on Linux and macOS too.
For the Android app: JDK 17 and the Android SDK (minSdk 30).

```bash
git clone https://github.com/Henner4746/code-autofill.git
cd code-autofill/companion
npm ci
npm run setup        # interactive; or: npm run setup -- gmail|outlook|phone|tokens
npm start
```

Load the extension: open `chrome://extensions`, enable *Developer mode*,
click *Load unpacked* and select the `extension/` folder. Sign in under
*Accounts*, or paste the extension token printed by `npm run setup -- tokens`
under *Advanced* to use the companion (German UI: *Konten*, *Erweitert*).

The project's public client IDs live in `android/.../Config.kt` and
`extension/config.js`. The Google Android client is bound to the release
signing key, so a debug build needs your own Google client ID, entered under
*Advanced* in the app (see [docs/own-oauth-client.md](docs/own-oauth-client.md)). Never commit a client
secret; the app and the extension use public clients only.

Your local configuration lives in `%USERPROFILE%\.code-autofill\config.json`.
It is outside the repository on purpose. Do not move it in.

## Running tests

```bash
cd companion
npm test                                   # all tests (node --test)
node --test --test-name-pattern="Steam"    # a subset
```

Every change to `extract.js`, `services.js`, `services.json`, `mailauth.js` or
`ingest.js` needs a test. For extraction bugs, add the offending message
(anonymized) to `shared/fixtures/extract-cases.json` together with
the expected code, or `null` if no code should be found.

For the extension, run its tests and check that the files it shares with the
companion are in sync. `extension/lib/extract.js`, `extension/lib/mailauth.js`
and `extension/lib/services.json` are generated from the companion; never edit
them by hand, regenerate them with `node extension/scripts/sync-shared.js`.

The shared test cases in `shared/fixtures/` are run by more than one
component: `extract-cases.json` by the companion and the Android unit tests,
`mailauth-cases.json` by the companion, the extension and the Android unit
tests, and `pairing-hosts.json` by the companion (its cases mirror the
Android app's `Pairing.kt`). A new case must pass everywhere it is run.

```bash
cd extension
node --test
node scripts/sync-shared.js --check
```

For the Android app (JDK 17, Android SDK):

```powershell
cd android
.\gradlew.bat lintDebug testDebugUnitTest assembleDebug
```

The Android app, the extension and the companion share one version number.
After a version change, check that all places agree:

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

ESLint checks the JavaScript in `companion/`, `extension/` and `scripts/` with
correctness rules only (no formatting rules). It lives in `tools/lint`, so the
components gain no dependency. Run it from the repository root:

```bash
npm ci --prefix tools/lint
npx --prefix tools/lint eslint -c tools/lint/eslint.config.js .
```

Rules that still report findings in the current code are set to `warn` in
`tools/lint/eslint.config.js`; new code should not add warnings.

CI runs the companion tests on Windows and Ubuntu (Node 22 and 24, one leg with
coverage), the extension tests, ESLint, the version, shared-file and privacy-text
consistency checks, and Android lint, unit tests and a debug build. CodeQL runs
on pull requests and on main, OpenSSF Scorecard on main.

## Adding a service

Services live in `shared/services.json`. A service tells the companion
which SMS senders and mail domains belong to it, and on which websites its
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
- **Avoid generic sender IDs.** If two services share a sender name, the
  companion ignores that name for both. Prefer the exact ID that shows up on
  the phone.
- **Banks, brokers, crypto and payment providers** are never auto-submitted.
  Add the `id` to the `FINANCE` set in `rust/crates/codehop-core/src/services.rs` or set `"noAuto": true`.
- **Add a test** in `companion/test/extract.test.js` that resolves a sample
  message from the new service to its domain.

If you do not know the sender ID or mail domain, open a
[new service request](https://github.com/Henner4746/code-autofill/issues/new?template=new_service.yml)
instead.

Personal or private services that should not be upstreamed go into
`companion/services.local.json` (same format, git-ignored, loaded first).

## Coding conventions

**JavaScript**

- CommonJS (`require` / `module.exports`) and `'use strict';` in every file.
- Node built-ins with the `node:` prefix (`require('node:fs')`).
- No new runtime dependencies without a good reason. Each one runs with
  access to your mail.
- Cross-platform paths: `path.join()`, `os.homedir()`.
- Never use `child_process` with `shell: true` on untrusted input.
- The extension has no build step and no dependencies. Keep it that way.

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
