<div align="center">

<img src="assets/logo.svg" alt="Codehop logo" width="96" height="96">

# Codehop

**2FA code autofill for Android and Chrome.** One-time codes from SMS and mail, filled where they belong, and only on the site that sent them.

<sub>Formerly Code Autofill. Only the display name changed; package ID, extension ID and settings are the same.</sub>

[![CI](https://img.shields.io/github/actions/workflow/status/Henner4746/code-autofill/ci.yml?branch=main&label=CI)](https://github.com/Henner4746/code-autofill/actions/workflows/ci.yml)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/Henner4746/code-autofill/badge)](https://scorecard.dev/viewer/?uri=github.com/Henner4746/code-autofill)
[![Latest release](https://img.shields.io/github/v/release/Henner4746/code-autofill?label=release)](https://github.com/Henner4746/code-autofill/releases/latest)
[![License](https://img.shields.io/github/license/Henner4746/code-autofill)](LICENSE)
[![Platforms](https://img.shields.io/badge/platforms-Android%20%7C%20Chrome%20%7C%20Windows-informational)](#requirements)

English | [Deutsch](README.de.md)

<br>

<img src="assets/demo.png" alt="A Contoso login page asks for a code. The suggestion bar offers the matching Contoso code and masks a Fabrikam code with a phishing warning. A moment later the code is filled in and submitted." width="820">

<sub>The SMS code for Contoso is filled in and submitted on <code>login.contoso.com</code>. The Fabrikam code is masked because it belongs to a different site.</sub>

</div>

## Contents

- [Overview](#overview)
- [Features](#features)
- [How it works](#how-it-works)
- [How it compares](#how-it-compares)
- [Requirements](#requirements)
- [Installation](#installation)
- [Configuration](#configuration)
- [Security model](#security-model)
- [Privacy](#privacy)
- [Supported services](#supported-services)
- [FAQ](#faq)
- [Roadmap](#roadmap)
- [Contributing](#contributing)
- [License](#license)

## Overview

Codehop picks up one-time codes from SMS, Gmail and Outlook.com as they arrive and offers them where you sign in: in the keyboard's suggestion strip on Android, and in Chrome on your PC. When a code belongs to the site in the active tab, the extension fills it in and submits the form.

Chrome's built-in SMS autofill works only on sites that use the WebOTP format, and password managers do not read email. Codehop handles both, and it binds every code to the service that sent it: a code is filled in automatically only on that service's own login domains.

Codehop has no account of its own and no server of its own. To read mail, you sign in with your existing Google or Microsoft account, and the app or extension then reads your mailbox directly from Google or Microsoft with read-only access. Optionally, a companion service on your own Windows PC reads mail and receives SMS from your phone instead. Codes are kept in memory only and discarded after 10 minutes.

The project has three components. Each one works on its own; the companion is optional.

| Component | Path | Purpose |
|---|---|---|
| Android app | [`android/`](android), [`rust/crates/codehop-android/`](rust/crates/codehop-android) | Kotlin user interface and system services, with the logic in a Rust library. Recognizes codes in incoming SMS, reads Gmail and Outlook.com after you sign in, offers codes in the keyboard suggestion strip, through the clipboard and an optional autofill service. Can forward SMS to the companion. |
| Chrome extension | [`extension/`](extension) | Manifest V3 extension whose decisions come from the Rust code compiled to WebAssembly ([`extension/wasm/`](extension/wasm), built from [`rust/crates/codehop-wasm/`](rust/crates/codehop-wasm)). Detects code fields, reads Gmail and Outlook.com after you sign in, fills and submits codes, shows the suggestion bar. Can also receive codes from the companion. |
| Companion (optional) | [`rust/crates/codehop-companion/`](rust/crates/codehop-companion) | A single Windows program, `codehop-companion.exe`, with no other runtime. Receives SMS from the phone and brings those codes into Chrome. Can also read Gmail over IMAP and Outlook.com over Microsoft Graph with your own credentials. |

All three use one Rust implementation of the rules, [`rust/crates/codehop-core/`](rust/crates/codehop-core): code extraction, sender verification, the service table, origin binding and the trust policy. The architecture is described in [docs/maintainers/rust.md](docs/maintainers/rust.md).

> [!IMPORTANT]
> **Google verification is pending.** From version 1.2.0, sign-in with Google and Microsoft uses the project's own public OAuth clients. Read access to Gmail is a restricted scope, and Google has not yet verified the app. Until it has, Google warns that the app is unverified and limits how many accounts can sign in. If Google sign-in is refused, you can enter your own Google client ID under **Advanced** in the app or the extension, as described in [Use your own OAuth client IDs](docs/own-oauth-client.md), or read Gmail through the [companion](#add-your-pc-sms-codes-in-chrome-plus-gmail-imap-and-outlook-through-the-companion), which does not depend on the maintainer's registration.

## Features

| Area | Details |
|---|---|
| Sources | SMS on the Android phone. Gmail and Outlook.com read directly by the app and the extension after sign-in (Gmail API and Microsoft Graph, read-only). With the companion: Gmail over IMAP IDLE, Outlook.com over Microsoft Graph, SMS forwarded from the phone. Spam folders are checked as well. |
| Filling | In Chrome, codes are filled in as soon as they arrive. Supports split single-digit inputs, shadow DOM and React, Vue and Angular inputs. A matching submit button is pressed, except on sites you marked with **Don't auto-submit on this site**. The popup lists recent codes with a countdown and offers **Fill on this page** for a code that belongs to the open site. |
| Suggestions | In Chrome, a suggestion bar at the code field, usable with the keyboard and screen readers. On Android, fresh codes appear in the Gboard suggestion strip, with optional inline autofill suggestions, and a Quick Settings tile copies the newest code. |
| Android app | A Material You main screen with dynamic color and dark mode: the newest code large and grouped, with service, source, age, trust label, expiry bar and one **Copy code** button. A setup checklist with **Send test code** to try everything with a dummy code. TalkBack reads codes digit by digit; layouts work at 200 % font size. |
| Across devices | With the companion, a code used on one device is greyed out on the others: filled in Chrome or copied on the phone, its notification disappears and the phone's clipboard is cleared. |
| Languages | The Android app, the Chrome extension and the companion are in English, and in German when the device, browser or system is set to German. |
| Origin binding | A code is filled automatically only when it belongs to the same service as the page in the tab. Codes for other services are masked and marked with a warning. |
| Sender verification | Mail codes are trusted only if the topmost `Authentication-Results` header shows DMARC or aligned DKIM pass. |
| Financial safeguards | Codes from banks, payment services and crypto exchanges, and any message that mentions a TAN or a payment, are never submitted automatically. |
| Extraction | Understands the WebOTP format `@domain #code` and code keywords in many languages. Filters out amounts, dates, phone numbers and order numbers. |
| Storage | Codes stay in memory for 10 minutes. Sign-in tokens are encrypted with a key from the Android Keystore on the phone; companion credentials are encrypted with Windows DPAPI. Logs show at most the first two characters of a code and never the text of a message. On the phone, notifications hide the digits on the lock screen and copied codes are marked as sensitive and cleared from the clipboard when they expire. |
| Networking | The app and the extension talk only to Google and Microsoft. With the companion, the phone reaches the PC over the local network or through Tailscale. No port forwarding and no third-party relay. |

<div align="center">
  <img src="assets/screenshots/03_hero_light.png" alt="Codehop main screen in the light theme: the newest code 739 201 from an SMS shown large with the label Bank or payment code, an expiry bar and a Copy code button; an earlier Amazon code below; setup shows All set." width="260">
  <img src="assets/screenshots/04_hero_dark.png" alt="The same main screen in the dark theme." width="260">
  <img src="assets/screenshots/01_empty_light.png" alt="The main screen before the first code: Waiting for codes with SMS as the active source, setup All set, and the Gmail and Outlook accounts with Sign in with Google and Sign in with Microsoft." width="260">
  <br><sub>The Android app. The newest code here is a bank code, so it is labeled and not copied automatically.</sub>
</div>

<div align="center">
  <img src="assets/keyboard-strip.png" alt="Android phone: a code from Gmail appears as a notification and as two entries in the keyboard's suggestion strip, one from the autofill service and one from the clipboard." width="720">
</div>

## How it works

**Phone and extension on their own.** The Android app recognizes codes in incoming SMS on the phone. After you sign in, it checks Gmail and Outlook.com every 3 seconds for 2 minutes when a code is expected (you open the app, a code field asks for autofill, or you tap the Quick Settings tile), every 20 seconds while the screen is on, and not at all while the screen is off. Spam, unverified, finance and TAN codes are shown with a label but never copied automatically or offered above the keyboard. The Chrome extension checks your mailbox when a page shows a code field and applies the same rules as the companion: it identifies the sending service, verifies the mail sender, and never auto-submits spam, finance or TAN codes. On the phone there is no web page to match against, so codes are offered in the suggestion strip and you choose where to use them.

**With the companion.** The Android app forwards SMS that contain a code to the companion on your PC, which pushes the code to Chrome over a loopback WebSocket. The companion can also read Gmail over IMAP IDLE and poll Outlook.com every 20 seconds, and it delivers mail codes back to the phone. When a code is used on one device, the companion tells the others, so it is greyed out everywhere.

<div align="center">
  <img src="assets/architecture.svg" alt="Architecture with the companion: SMS (through the Android app), Gmail (IMAP IDLE) and Outlook.com (Microsoft Graph) feed the companion on the PC. The companion extracts the code, verifies the sender, maps it to login domains, applies the policy and keeps it in memory for 10 minutes. It pushes codes to the Chrome extension over a loopback WebSocket and to the Android app over long polling." width="900">
  <br><sub>The companion path. Without the companion, the app and the extension run the same steps themselves.</sub>
</div>

In every path, the sending service is identified from the SMS sender name, the verified mail domain or the WebOTP origin. The [service table](docs/services.md) maps each service to the domains where its codes are valid. If that service matches the site in the active tab, the extension fills in the code and submits the form; otherwise the code is offered as a suggestion only.

The full pipeline, the scoring rules and the auto-submit decision table are described in [docs/how-it-works.md](docs/how-it-works.md).

## How it compares

Other tools fill or copy one-time codes too. This table compares the properties Codehop was built around. It reflects the sources listed below as of December 2026; features change, and corrections are welcome.

| | Origin binding | Outlook.com | SMS from the phone to the PC | Works without a Google account | Open source |
|---|---|---|---|---|---|
| **Codehop** | Yes, for every code: filled in automatically only on the sending service's login domains | Yes, direct sign-in with Microsoft Graph | Yes, to Chrome on Windows with the optional companion | Yes for SMS and Outlook.com; Gmail needs your Google account | Yes, MIT |
| **Apple Security Code AutoFill**[^apple-otc][^apple-mac][^apple-mail] | For SMS in the domain-bound format `@example.com #123456` | Codes from accounts set up in Apple Mail (iOS 17, macOS Sonoma or later) | To a Mac, from an iPhone that forwards its text messages | Yes; Apple devices only | No |
| **Google Messages and Chrome WebOTP**[^messages][^webotp] | For SMS in the WebOTP format `@example.com #123456`, in Chrome | No | Only WebOTP-format SMS, to desktop Chrome signed in to the same Google account as Chrome on the phone | Not documented for Messages; cross-device WebOTP: no | No |
| **Chrome "Enable Gmail OTP Autofill" flag**[^gmail-otp] | Not documented | No, Gmail only | No | No, it reads Gmail | Experimental and off by default (Chrome Canary) |
| **Password managers** (built-in TOTP)[^bitwarden][^keepassxc] | Yes, for codes they generate themselves, matched to the saved site | No, they do not read mail | No | Yes | Some, for example Bitwarden and KeePassXC |
| **Copy SMS Code** (OTP Helper, F-Droid)[^otphelper] | No; codes are copied to the clipboard | Indirectly, through notifications of a mail app | No | Yes | Yes, AGPL-3.0 |
| **2FHey**, **MessAuto** (macOS)[^2fhey][^messauto] | No; codes are copied or pasted into the focused field | 2FHey: no. MessAuto: accounts in Apple Mail | To a Mac whose Messages app receives the iPhone's SMS | Yes | Yes: 2FHey CC0-1.0 (binaries sold separately), MessAuto MIT |

Each tool has strengths the table does not show: Apple's and Google's features need no extra app, and password managers protect accounts without relying on SMS or mail at all. Where a service offers an authenticator app or a passkey, that remains the stronger choice.

[^apple-otc]: Apple Developer, [One-time codes](https://developer.apple.com/documentation/security/one-time-codes).
[^apple-mac]: MacRumors, [How to use Security Code AutoFill in iOS 12 and macOS Mojave](https://www.macrumors.com/how-to/use-secure-code-autofill-ios-12-macos-mojave/).
[^apple-mail]: Techlicious, [Safari's new feature auto-fills verification codes](https://www.techlicious.com/blog/effortless-logins-safaris-new-feature-auto-fills-verification-codes/).
[^messages]: Google Messages Help, [More features in Google Messages](https://support.google.com/messages/answer/10456318) (copying verification codes).
[^webotp]: Chrome for Developers, [Verify phone numbers on the web with the WebOTP API](https://developer.chrome.com/docs/identity/web-apis/web-otp).
[^gmail-otp]: PiunikaWeb, [Chrome testing Gmail OTP autofill](https://piunikaweb.com/2026/08/26/chrome-testing-gmail-otp-autofill/) (August 2026).
[^bitwarden]: Bitwarden Help, [Integrated authenticator](https://bitwarden.com/help/integrated-authenticator/).
[^keepassxc]: [KeePassXC](https://keepassxc.org/).
[^otphelper]: F-Droid, [Copy SMS Code - OTP Helper](https://f-droid.org/packages/io.github.jd1378.otphelper/); source at [jd1378/otphelper](https://github.com/jd1378/otphelper).
[^2fhey]: [SoFriendly/2fhey](https://github.com/SoFriendly/2fhey).
[^messauto]: [LeeeSe/MessAuto](https://github.com/LeeeSe/MessAuto).

## Requirements

| Component | Requirement |
|---|---|
| Android app | Android 11 (API level 30) or later |
| Chrome extension | Google Chrome 116 or later. Brave and Microsoft Edge work the same way; see [docs/setup-chrome.md](docs/setup-chrome.md#brave-and-microsoft-edge). |
| Mail accounts | A Google account (Gmail) or a personal Microsoft account (Outlook.com, Hotmail, Live). Direct sign-in needs no app password and no app registration of your own. |
| Companion (optional) | Windows 10 or 11. The release is one 64-bit program (`codehop-companion.exe`) and needs no other runtime; building it from source needs [Rust](https://rustup.rs) 1.85 or later. Its own mail sources need a Gmail app password or a free Microsoft Entra app registration; see [Gmail](docs/setup-gmail.md) and [Outlook](docs/setup-outlook.md). |

Each component can be used alone: the app without a PC, the extension without a phone, or all three together.

### Android 17 and the target API level

Android 17 holds back SMS that contain one-time codes from SMS-reading apps for up to three hours. For ordinary code SMS this applies only to apps that target API level 37 or higher. Codehop therefore deliberately stays at target API level 36, so ordinary code SMS keep arriving instantly on Android 17. SMS in the WebOTP format (`@example.com #123456`) are held on every Android 17 device, whatever the target API level. Mail codes are not affected. The target will be raised only when store rules require it, and this README will say what changes then. Details: [docs/setup-android.md](docs/setup-android.md#android-17-otp-sms-hold).

## Installation

Builds of the Android app, the extension and the companion are attached to the [latest release](https://github.com/Henner4746/code-autofill/releases/latest). Releases are built by GitHub Actions from the tagged source: `codehop-<version>.apk`, `codehop-chrome-extension-<version>.zip` and `codehop-companion.exe` come with `SHA256SUMS.txt` and build provenance attestations. From 2.0.0 on, the companion is released as this single executable. How to check them: [docs/maintainers/releasing.md](docs/maintainers/releasing.md#5-verify-checksums-and-attestations).

> [!NOTE]
> The Android app, the extension and the companion are available in English and German. The app follows the device language, the extension the browser's language and the companion the system locale (override with `CODEHOP_LANG=en` or `de`).

### Phone only: sign in with Google or Microsoft

1. Install the app in one of these ways:
   - **GitHub Releases.** Download the APK from the [latest release](https://github.com/Henner4746/code-autofill/releases/latest) and open it on the phone. This APK keeps itself up to date: about once a day, preferably over Wi-Fi, it asks GitHub for a newer release, downloads it in the background and checks it against the signed `update.json` of the release. A notification then says **Codehop X.Y.Z is ready**; one tap installs it after Android's own prompt (the first time, Android asks you to allow Codehop to install apps). Your codes, sign-ins and settings stay. **Advanced** shows the last check and has **Check for updates** and the switch **Check for updates automatically**.
   - **Obtainium.** Add the app in [Obtainium](https://github.com/ImranR98/Obtainium) with the repository URL `https://github.com/Henner4746/code-autofill` to receive updates directly from GitHub Releases. Obtainium installs the same APK, so you may want to turn off **Check for updates automatically** in the app.
   - **From source.** Build `android/` with Android Studio or `gradlew assembleDebug`.
2. Grant the SMS and notification permissions when the app asks.
3. Under **Accounts**, tap **Sign in with Google** or **Sign in with Microsoft** and confirm in the browser. The app asks only for read access to your mail.
4. Optional: expand **Setup** and tap **Send test code** to see how a code arrives, and add the **Codehop** tile to Quick Settings.

If Google warns that the app is unverified or refuses the sign-in, see the note in the [Overview](#overview) and the [FAQ](#faq).

> [!NOTE]
> On Android 13 and later, permissions for sideloaded apps can be blocked as a restricted setting. On Android 15 and later this includes SMS access. Open **Settings > Apps > Codehop**, open the overflow menu and select **Allow restricted settings**, then grant the permission again.

Details, including battery settings and the optional autofill service: [docs/setup-android.md](docs/setup-android.md).

### Add your PC: SMS codes in Chrome, plus Gmail IMAP and Outlook through the companion

**Chrome extension.** The extension is not yet listed in the Chrome Web Store and is loaded as an unpacked extension.

1. Download the extension ZIP from the [latest release](https://github.com/Henner4746/code-autofill/releases/latest) and extract it, or use the `extension/` folder of the repository.
2. Open `chrome://extensions` and turn on **Developer mode**.
3. Select **Load unpacked** and choose the extracted folder.
4. In the options, sign in with Google or Microsoft. Mail codes then reach Chrome without the companion.

Details: [docs/setup-chrome.md](docs/setup-chrome.md).

**Companion (optional).** The companion is needed to get SMS codes from the phone into Chrome. It can also read Gmail over IMAP with an app password and Outlook.com with your own Microsoft Entra app registration, independent of the maintainer's OAuth registrations.

Download `codehop-companion.exe` from the [latest release](https://github.com/Henner4746/code-autofill/releases/latest) and put it in a folder where it can stay: the autostart task runs the program from that path. Then, in PowerShell in that folder:

```powershell
.\codehop-companion.exe setup     # prints the tokens, then offers Gmail, Outlook and the phone; each can be skipped
.\codehop-companion.exe           # run in the foreground (same as "run"); Ctrl+C stops it
```

The commands below are written as `codehop-companion <command>`; run them the same way, or add the folder to `PATH`. To build the program from source instead: `git clone https://github.com/Henner4746/code-autofill.git`, then `cd code-autofill\rust` and `cargo build --release -p codehop-companion`; the program is `rust\target\release\codehop-companion.exe`.

To check the setup, run `codehop-companion doctor`: a read-only self-check of the companion version, the configuration, tokens, stored secrets, Gmail and Outlook reachability, the port, automatic updates, the autostart task and the firewall rule, with one OK, WARN or FAIL line each and a fix for every problem. It changes nothing. `codehop-companion --version` prints the version.

To start the companion hidden at every Windows sign-in and restart it after a crash, run `codehop-companion autostart install`. It registers the Task Scheduler task "Codehop", which runs `codehop-companion.exe run --log` and writes `companion.log` in the configuration folder (`%USERPROFILE%\.code-autofill` by default). Remove the task with `codehop-companion autostart remove`; add `--what-if` to either command to see what it would change. If you move the program, run `autostart install` again. Individual parts can be set up later with `codehop-companion setup gmail`, `setup outlook`, `setup phone` or `setup tokens`.

**Updates.** The companion updates itself. A few minutes after it starts and then once a day it asks GitHub for the latest published release, and installs a newer one only if its `update.json` is signed with the Codehop release key built into the program and the downloaded file matches the signed size and SHA-256. It waits while a code is waiting, restarts itself in the background and goes back to the previous version if the new one does not come up. The request carries no personal data, only the version in the User-Agent (see [PRIVACY.md](PRIVACY.md)). `codehop-companion update` checks and installs now, `codehop-companion update --check` only reports, and `doctor` shows the last check. To turn the automatic check off, add `"autoUpdate": false` to `config.json`. The folder of the program must be writable for your Windows user (for example `%LOCALAPPDATA%\Programs\Codehop`, not `C:\Program Files`).

Coming from the 1.x Node.js companion: the configuration, the Gmail app password and the Outlook sign-in in `%USERPROFILE%\.code-autofill` are used as they are. The `npm run` scripts are now subcommands of the program, and `codehop-companion autostart install` replaces an autostart task that still starts the Node.js companion.

Connect the extension: open its options, expand the companion section under **Advanced** (German UI: *Erweitert*), paste the extension token printed by `codehop-companion setup tokens` and keep the default port `47823`.

Pair the phone: run `codehop-companion setup phone`. If the phone is connected over USB with `adb`, the wizard pairs it automatically. Otherwise it prints the server address and the phone token to enter under **Advanced** in the app. To let the phone reach the PC, allow the port on private networks (PowerShell as administrator):

```powershell
New-NetFirewallRule -DisplayName "Codehop companion" -Direction Inbound -Protocol TCP -LocalPort 47823 -Profile Private -Action Allow
```

Source-specific guides: [Gmail](docs/setup-gmail.md), [Outlook.com](docs/setup-outlook.md). Pairing, firewall and Tailscale: [docs/setup-android.md](docs/setup-android.md#add-your-pc-pair-with-the-companion).

## Configuration

The app and the extension keep their settings on the device. The companion stores its configuration in `%USERPROFILE%\.code-autofill\config.json`. The folder can be changed with the `CODE_AUTOFILL_HOME` environment variable. Encrypted credentials are stored in the same folder.

| Document | Contents |
|---|---|
| [docs/setup-android.md](docs/setup-android.md) | Sign-in, app permissions, autofill service, Quick Settings tile, test code, pairing with the companion, firewall, Tailscale |
| [docs/setup-chrome.md](docs/setup-chrome.md) | Extension installation, sign-in, companion token, permissions |
| [docs/setup-gmail.md](docs/setup-gmail.md) | Gmail by direct sign-in or through the companion (app password, IMAP folders) |
| [docs/setup-outlook.md](docs/setup-outlook.md) | Outlook.com by direct sign-in or through the companion (Entra app registration) |
| [docs/own-oauth-client.md](docs/own-oauth-client.md) | Your own Google project and Microsoft app registration, entered under **Advanced** |
| [docs/how-it-works.md](docs/how-it-works.md#configuration-reference) | Pipeline, decision table and the companion's configuration reference |
| [docs/api.md](docs/api.md) | Companion HTTP and WebSocket API, third-party SMS forwarders, HMAC signatures |
| [docs/services.md](docs/services.md) | Service table and `services.local.json` overrides |

## Security model

An autofill tool for one-time codes must not become a tool for phishing them. The app, the extension and the companion enforce these rules:

- **Origin binding.** A code is filled and submitted automatically only if the top-level page's host is one of its service's login domains or a subdomain of one. Embedded frames cannot claim a different origin. Only codes younger than 5 minutes are filled automatically.
- **Mismatch warning.** A code that belongs to a different service than the current page is masked and requires two deliberate clicks to use.
- **Verified mail senders.** Mail codes are submitted automatically only with DMARC pass or aligned DKIM pass in the topmost `Authentication-Results` header. Freemail sender domains never map to a site.
- **Restricted categories.** Codes from the spam folder, from financial services, and from messages that mention a TAN, payment or transfer are offered but never submitted automatically.
- **Read-only mail access.** Direct sign-in requests only `gmail.readonly` for Google and `Mail.Read` for Microsoft. Nothing is marked as read, moved or deleted.
- **No persistence of codes.** Codes exist only in memory and expire after 10 minutes. Logs show at most the first two characters of a code, followed by a fixed mask, and never a subject or message text.
- **Private on the phone.** Notifications hide the digits on the lock screen. Copied codes are marked as sensitive and cleared from the clipboard when they expire. The Quick Settings tile shows a code's service and age, never its digits.
- **Same rules everywhere.** The Android app, the extension and the companion use one Rust implementation (`codehop-core`) of the sender verification and the spam, finance and TAN rules, tested against shared test cases.
- **Pairing only on your own network.** A pairing link shows its target and needs confirmation, and only loopback, private LAN and Tailscale addresses with a token of at least 16 characters are accepted. The companion's SMS endpoint needs the phone token, accepts at most 4 KB per message and 30 messages per minute, and discards the SMS text right after extraction.
- **Encrypted credentials.** On the phone, sign-in tokens are encrypted with AES-256-GCM using a key held in the Android Keystore. In the companion, the Gmail app password and Microsoft tokens are encrypted with Windows DPAPI for the current Windows user.
- **Scoped companion tokens.** The extension token is accepted only from loopback and only from a `chrome-extension://` origin. Devices on the network need a separate phone token that is valid only for the phone endpoints. Tokens are compared in constant time.
- **Optional HMAC.** With `smsHmacSecret` set, every SMS submission to the companion must carry a valid `X-Signature` header.

The threat model and its limits are described in [SECURITY.md](SECURITY.md) and [docs/how-it-works.md](docs/how-it-works.md#security-model). To report a vulnerability, follow [SECURITY.md](SECURITY.md). Do not open a public issue.

## Privacy

Codehop has no server of its own: no Codehop account, no analytics, no advertising. The Android app reads incoming SMS, and the app and the Chrome extension read mail directly from Google or Microsoft with read-only access, only to find one-time codes. All processing happens on your device or, with the optional companion, on your own PC. Codes stay in memory for at most 10 minutes and are never written to disk or sent to anyone. Codehop's use and transfer of information received from Google APIs adheres to the [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy), including the Limited Use requirements.

The full policy, with every scope by name and the Chrome Web Store disclosure, is in [PRIVACY.md](PRIVACY.md) and on the [project website](https://henner4746.github.io/code-autofill/privacy.html).

## Supported services

The built-in service table covers 78 services, including Microsoft, Google, Apple, Amazon, GitHub, Discord, Steam, PayPal, Cloudflare and many German providers. Each entry maps SMS sender names and mail domains to every domain where the code is valid.

Codes from senders outside the table still work: for verified mail, the sender's own domain is used as the login domain, and all other codes appear as suggestions. With the companion, additional services can be defined in a `services.local.json` next to `codehop-companion.exe` or in `%USERPROFILE%\.code-autofill`.

See [docs/services.md](docs/services.md) for the full list.

## FAQ

<details>
<summary><b>How is this different from Chrome's built-in code autofill?</b></summary>

Chrome's WebOTP support fills SMS codes only on sites that send the `@domain #code` format, and on desktop it requires a synced Android phone running Chrome. It does not read email. Codehop supports that format as well as plain-text codes, covers Gmail and Outlook, and works on any site with a code field.
</details>

<details>
<summary><b>Do I need a PC, or an Android phone?</b></summary>

Neither is required for the other. The Android app works on its own with SMS and, after sign-in, with Gmail and Outlook.com. The Chrome extension works on its own with Gmail and Outlook.com. The companion on a Windows PC is needed only to bring SMS codes from the phone into Chrome, or if you prefer IMAP and your own app registration to direct sign-in.
</details>

<details>
<summary><b>Does it work with an iPhone?</b></summary>

There is no iOS app, because iOS does not allow apps to read SMS. The Chrome extension works without a phone. Any client that can send a request to the companion's `/api/sms` endpoint with the phone token can deliver messages; this is untested on iOS.
</details>

<details>
<summary><b>Is any data sent to third parties?</b></summary>

No. The app and the extension connect only to Google and Microsoft to sign you in and read your mail. The companion connects only to the mail providers you configure, and the phone connects directly to your PC. There is no telemetry, no analytics and no relay server.
</details>

<details>
<summary><b>Why does Google warn that the app is unverified?</b></summary>

Google shows this warning for apps that request mail access until the app has passed Google's verification. Codehop's Google project has not completed that verification yet. To continue, select **Advanced** and then **Go to …** followed by the app name shown there. If you use your own client ID, the warning names your own project; a Google project in Personal mode shows no warning at all. See [Use your own OAuth client IDs](docs/own-oauth-client.md).
</details>

<details>
<summary><b>Does it drain the battery?</b></summary>

It stays idle when no code is expected. With the screen off the Android app does not poll mail at all; SMS arrive through the system without polling. When a code is likely to be needed (a code field asks for autofill, the app or its notification is opened) it checks mail every 3 seconds for 2 minutes, otherwise every 20 seconds while the screen is on. The Chrome extension checks mail only while a page shows a code field and is otherwise idle. Changes are measured before and after on an emulator and with the benchmarks in the repository; see the [changelog](CHANGELOG.md).
</details>

<details>
<summary><b>Will it ever submit a bank TAN automatically?</b></summary>

No. Financial services are marked as never auto-submit, and any message that mentions a TAN, payment or transfer is offered as a suggestion only.
</details>

## Roadmap

**Next**

- Google's app verification for Gmail read access

**Later**

- QR-code pairing as an alternative to `adb` and manual entry
- Generic IMAP providers (for example GMX, WEB.DE, Yahoo, Proton Mail Bridge)
- Microsoft 365 work and school accounts
- Companion for macOS and Linux
- A Firefox build (Brave and Microsoft Edge already run the Chrome build)
- Listings in the Chrome Web Store and F-Droid

Changes in each release are listed in [CHANGELOG.md](CHANGELOG.md).

## Contributing

Contributions are welcome, in particular new entries for the service table and test cases for code extraction. Read [CONTRIBUTING.md](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md) before opening a pull request, and run the tests and the linter:

```powershell
cd rust
cargo test --workspace
cd ..\extension
node --test
cd ..
npm ci --prefix tools/lint
npx --prefix tools/lint eslint -c tools/lint/eslint.config.js .
```

The Android tests, the WebAssembly build of the extension and the toolchain versions are described in [CONTRIBUTING.md](CONTRIBUTING.md).

Never include real codes, phone numbers, email addresses or tokens in issues, tests or screenshots.

## License

Codehop is released under the [MIT License](LICENSE).

Codehop is an independent project and is not affiliated with Google, Microsoft or any of the services listed in this repository.
