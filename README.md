<div align="center">

<img src="assets/logo.svg" alt="Code Autofill logo" width="96" height="96">

# Code Autofill

Self-hosted autofill for one-time codes from SMS, Gmail and Outlook, in Chrome and on Android.

[![CI](https://img.shields.io/github/actions/workflow/status/Henner4746/code-autofill/ci.yml?branch=main&label=CI)](https://github.com/Henner4746/code-autofill/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/Henner4746/code-autofill?label=release)](https://github.com/Henner4746/code-autofill/releases/latest)
[![License](https://img.shields.io/github/license/Henner4746/code-autofill)](LICENSE)
[![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20Chrome%20%7C%20Android-informational)](#requirements)

English | [Deutsch](README.de.md)

<br>

<img src="assets/demo.png" alt="A Contoso login page asks for a code. The suggestion bar offers the matching Contoso code and masks a Fabrikam code with a phishing warning. A moment later the code is filled in and submitted." width="820">

<sub>The SMS code for Contoso is filled in and submitted on <code>login.contoso.com</code>. The Fabrikam code is masked because it belongs to a different site.</sub>

</div>

## Contents

- [Overview](#overview)
- [Features](#features)
- [How it works](#how-it-works)
- [Requirements](#requirements)
- [Installation](#installation)
- [Configuration](#configuration)
- [Security model](#security-model)
- [Supported services](#supported-services)
- [FAQ](#faq)
- [Roadmap](#roadmap)
- [Contributing](#contributing)
- [License](#license)

## Overview

Code Autofill receives one-time codes from SMS, Gmail and Outlook.com as they arrive and offers them where you sign in: in Chrome on a Windows PC, and in the keyboard's suggestion strip on Android. When a code belongs to the site in the active tab, the extension fills it in and submits the form.

All processing happens in a companion service on your own PC. There is no cloud service and no account. The companion holds codes in memory only and discards them after 10 minutes.

Chrome's built-in SMS autofill works only on sites that use the WebOTP format, and password managers do not read email. Code Autofill handles both, and it binds every code to the service that sent it: a code is filled in automatically only on that service's own login domains.

The project has three components:

| Component | Path | Purpose |
|---|---|---|
| Companion | [`companion/`](companion) | Node.js service on the PC. Reads mail, receives SMS from the phone, extracts and classifies codes, serves them over a local HTTP and WebSocket API. |
| Extension | [`extension/`](extension) | Chrome extension (Manifest V3). Detects code fields, fills and submits codes, shows the suggestion bar. |
| Android app | [`android/`](android) | Kotlin app. Forwards SMS to the companion, receives mail codes, offers codes through the clipboard and an optional autofill service. |

## Features

| Area | Details |
|---|---|
| Sources | SMS from an Android phone, Gmail over IMAP IDLE, Outlook.com and Hotmail over Microsoft Graph. Spam folders are checked as well. |
| Filling | Codes are pushed to the extension over a WebSocket and filled in immediately. Supports split single-digit inputs, shadow DOM and React, Vue and Angular inputs. A matching submit button is pressed. |
| Suggestion bar | In Chrome, a suggestion bar above the code field. On Android, fresh codes appear in the Gboard suggestion strip, with optional inline autofill suggestions. |
| Origin binding | A code is filled automatically only when it belongs to the same service as the page in the tab. Codes for other services are masked and marked with a warning. |
| Sender verification | Mail codes are trusted only if the topmost `Authentication-Results` header shows DMARC or aligned DKIM pass. |
| Financial safeguards | Codes from banks, payment services and crypto exchanges, and any message that mentions a TAN or a payment, are never submitted automatically. |
| Extraction | Understands the WebOTP format `@domain #code` and code keywords in many languages. Filters out amounts, dates, phone numbers and order numbers. |
| Storage | Codes stay in memory for 10 minutes. Credentials are encrypted with Windows DPAPI. Logs never contain a code. |
| Networking | The phone reaches the PC over the local network or through Tailscale. No port forwarding and no third-party relay. |

<div align="center">
  <img src="assets/keyboard-strip.png" alt="Android phone: a code from Gmail appears as a notification and as two entries in the keyboard's suggestion strip, one from the autofill service and one from the clipboard." width="720">
</div>

## How it works

<div align="center">
  <img src="assets/architecture.svg" alt="Architecture: SMS (through the Android app), Gmail (IMAP IDLE) and Outlook.com (Microsoft Graph) feed the companion on the PC. The companion extracts the code, verifies the sender, maps it to login domains, applies the policy and keeps it in memory for 10 minutes. It pushes codes to the Chrome extension over a loopback WebSocket and to the Android app over long polling." width="900">
</div>

The Android app forwards incoming SMS to the companion, Gmail delivers new mail over IMAP IDLE, and Outlook.com is polled every 20 seconds. The companion extracts the code and identifies the sending service from the SMS sender name, the verified mail domain or the WebOTP origin. The [service table](docs/services.md) maps each service to the domains where its codes are valid. If that service matches the site in the active tab, the extension fills in the code and submits the form; otherwise the code is offered as a suggestion only. When a code field gains focus, the extension notifies the companion, which then polls Outlook every 3 seconds for 2 minutes and checks Gmail immediately.

The full pipeline, the scoring rules and the auto-submit decision table are described in [docs/how-it-works.md](docs/how-it-works.md).

## Requirements

| Component | Requirement |
|---|---|
| Companion | Windows 10 or 11, [Node.js](https://nodejs.org) 22 or later |
| Extension | Google Chrome 116 or later |
| Android app | Android 11 (API level 30) or later. Optional; needed only for SMS codes and keyboard suggestions. |
| Gmail source | A Google account with 2-Step Verification and an app password |
| Outlook source | A personal Microsoft account (Outlook.com, Hotmail) and a free app registration in Microsoft Entra |

A setup with mail sources and the extension only, without a phone, is fully supported.

## Installation

Builds of the Android app and the extension are attached to the [latest release](https://github.com/Henner4746/code-autofill/releases/latest).

> [!NOTE]
> The companion's setup wizard and the extension's interface are currently in German. The Android app is available in English and German.

### 1. Companion

```powershell
git clone https://github.com/Henner4746/code-autofill.git
cd code-autofill\companion
npm install
npm run setup        # tokens, Gmail, Outlook, phone; each step can be skipped
npm start            # run in the foreground
```

To start the companion hidden at every Windows sign-in and restart it after a crash, run `npm run autostart`. Remove the task with `npm run autostart -- -Remove`. Individual parts can be set up later with `npm run setup -- gmail`, `-- outlook`, `-- phone` or `-- tokens`.

Source-specific guides: [Gmail](docs/setup-gmail.md), [Outlook.com](docs/setup-outlook.md).

### 2. Chrome extension

The extension is not yet listed in the Chrome Web Store and is loaded as an unpacked extension.

1. Download `code-autofill-chrome-extension-<version>.zip` from the [latest release](https://github.com/Henner4746/code-autofill/releases/latest) and extract it, or use the `extension/` folder of the repository.
2. Open `chrome://extensions` and turn on **Developer mode**.
3. Select **Load unpacked** and choose the extracted folder.
4. In the extension options, paste the extension token printed by `npm run setup -- tokens`. Keep the default port `47823`.

Details: [docs/setup-chrome.md](docs/setup-chrome.md).

### 3. Android app

Install the app in one of these ways:

- **GitHub Releases.** Download `code-autofill-<version>.apk` from the [latest release](https://github.com/Henner4746/code-autofill/releases/latest) and open it on the phone.
- **Obtainium.** Add the app in [Obtainium](https://github.com/ImranR98/Obtainium) with the repository URL `https://github.com/Henner4746/code-autofill` to receive updates directly from GitHub Releases.
- **From source.** Build `android/` with Android Studio or `gradlew assembleDebug`.

Grant the SMS and notification permissions when the app asks.

> [!NOTE]
> On Android 13 and later, permissions for sideloaded apps can be blocked as a restricted setting. On Android 15 and later this includes SMS access. Open **Settings > Apps > Code Autofill**, open the overflow menu and select **Allow restricted settings**, then grant the permission again.

Pair the phone with the companion:

```powershell
npm run setup -- phone
```

If the phone is connected over USB with `adb`, the wizard pairs it automatically. Otherwise it prints the server address and the phone token to enter in the app. To let the phone reach the PC, allow the port on private networks (PowerShell as administrator):

```powershell
New-NetFirewallRule -DisplayName "Code Autofill" -Direction Inbound -Protocol TCP -LocalPort 47823 -Profile Private -Action Allow
```

Details, including Tailscale and the optional autofill service: [docs/setup-android.md](docs/setup-android.md).

## Configuration

The companion stores its configuration in `%USERPROFILE%\.code-autofill\config.json`. The folder can be changed with the `CODE_AUTOFILL_HOME` environment variable. Encrypted credentials are stored in the same folder.

| Document | Contents |
|---|---|
| [docs/setup-gmail.md](docs/setup-gmail.md) | Gmail app password, IMAP folders, troubleshooting |
| [docs/setup-outlook.md](docs/setup-outlook.md) | Microsoft Entra app registration, device-code sign-in |
| [docs/setup-chrome.md](docs/setup-chrome.md) | Extension installation, token, badge states, permissions |
| [docs/setup-android.md](docs/setup-android.md) | App permissions, pairing, firewall, Tailscale, autofill service |
| [docs/how-it-works.md](docs/how-it-works.md#configuration-reference) | Configuration reference with all keys and defaults |
| [docs/api.md](docs/api.md) | HTTP and WebSocket API, third-party SMS forwarders, HMAC signatures |
| [docs/services.md](docs/services.md) | Service table and `services.local.json` overrides |

## Security model

An autofill tool for one-time codes must not become a tool for phishing them. The companion and the extension enforce these rules:

- **Origin binding.** A code is filled and submitted automatically only if its service's login domains include the registrable domain of the top-level page. Embedded frames cannot claim a different origin. Only codes younger than 5 minutes are filled automatically.
- **Mismatch warning.** A code that belongs to a different service than the current page is masked and requires two deliberate clicks to use.
- **Verified mail senders.** Mail codes are submitted automatically only with DMARC pass or aligned DKIM pass in the topmost `Authentication-Results` header. Freemail sender domains never map to a site.
- **Restricted categories.** Codes from the spam folder, from financial services, and from messages that mention a TAN, payment or transfer are offered but never submitted automatically.
- **No persistence.** Codes exist only in memory and expire after 10 minutes. Logs show `******` in place of a code.
- **Encrypted credentials.** The Gmail app password and Microsoft tokens are encrypted with Windows DPAPI for the current Windows user.
- **Scoped tokens.** The extension token is accepted only from loopback and only from a `chrome-extension://` origin. Devices on the network need a separate phone token that is valid only for the phone endpoints. Tokens are compared in constant time.
- **Optional HMAC.** With `smsHmacSecret` set, every SMS submission must carry a valid `X-Signature` header.

The threat model and its limits are described in [docs/how-it-works.md](docs/how-it-works.md#security-model). To report a vulnerability, follow [SECURITY.md](SECURITY.md). Do not open a public issue.

## Supported services

The built-in service table covers 78 services, including Microsoft, Google, Apple, Amazon, GitHub, Discord, Steam, PayPal, Cloudflare and many German providers. Each entry maps SMS sender names and mail domains to every domain where the code is valid.

Codes from senders outside the table still work: for verified mail, the sender's own domain is used as the login domain, and all other codes appear in the suggestion bar. Additional services can be defined in `companion/services.local.json`.

See [docs/services.md](docs/services.md) for the full list.

## FAQ

<details>
<summary><b>How is this different from Chrome's built-in code autofill?</b></summary>

Chrome's WebOTP support fills SMS codes only on sites that send the `@domain #code` format, and on desktop it requires a synced Android phone running Chrome. It does not read email. Code Autofill supports that format as well as plain-text codes, covers Gmail and Outlook, and works on any site with a code field.
</details>

<details>
<summary><b>Do I need an Android phone?</b></summary>

No. Mail sources and the Chrome extension work without a phone. The Android app adds SMS codes and keyboard suggestions.
</details>

<details>
<summary><b>Does it work with an iPhone?</b></summary>

There is no iOS app, because iOS does not allow apps to read SMS. Mail sources and the extension work without a phone. Any client that can send a request to `/api/sms` with the phone token can deliver messages to the companion; this is untested on iOS.
</details>

<details>
<summary><b>Is any data sent to third parties?</b></summary>

No. The companion connects only to the mail providers you configure, and the phone connects directly to your PC. There is no telemetry, no analytics and no relay server.
</details>

<details>
<summary><b>Does Android 17 delay code SMS?</b></summary>

Android 17 holds back SMS containing one-time codes from SMS-reading apps for up to three hours. For ordinary code SMS this applies only to apps targeting API level 37. The app targets API level 36, so these messages arrive without delay. Messages in the WebOTP format are held on every Android 17 device. See [docs/setup-android.md](docs/setup-android.md#android-17-otp-sms-hold).
</details>

<details>
<summary><b>Will it ever submit a bank TAN automatically?</b></summary>

No. Financial services are marked as never auto-submit, and any message that mentions a TAN, payment or transfer is offered as a suggestion only.
</details>

## Roadmap

**Planned for 1.1**

- Sign in with Google and Microsoft directly in the Android app and the extension. App passwords, a separate Microsoft Entra app registration and PC pairing will no longer be required.
- The companion becomes optional. It will only be needed to bring SMS codes into Chrome on the PC.

**Later**

- English interface for the setup wizard and the extension
- QR-code pairing as an alternative to `adb` and manual entry
- Generic IMAP providers (for example GMX, WEB.DE, Yahoo, Proton Mail Bridge)
- Microsoft 365 work and school accounts
- Companion for macOS and Linux
- Firefox and Edge builds
- Listings in the Chrome Web Store and F-Droid

Changes in each release are listed in [CHANGELOG.md](CHANGELOG.md).

## Contributing

Contributions are welcome, in particular new entries for the service table and test cases for code extraction. Read [CONTRIBUTING.md](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md) before opening a pull request, and run the tests:

```powershell
cd companion
npm test
```

Never include real codes, phone numbers, email addresses or tokens in issues, tests or screenshots.

## License

Code Autofill is released under the [MIT License](LICENSE).

Code Autofill is an independent project and is not affiliated with Google, Microsoft or any of the services listed in this repository.
