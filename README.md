<div align="center">

<a href="README.md">English</a> · <a href="README.de.md">Deutsch</a>

<br><br>

<img src="assets/logo.svg" alt="Code Autofill logo" width="104" height="104">

# Code Autofill

### Stop typing 2FA codes.

**One-time codes from SMS, Gmail and Outlook, filled into the right login form the moment they arrive.**<br>
Self-hosted on your own PC · no cloud, no account · codes never touch the disk.

[![Node.js >= 22](https://img.shields.io/badge/node-%3E%3D22-339933?logo=nodedotjs&logoColor=white)](companion/package.json)
[![Chrome MV3](https://img.shields.io/badge/Chrome-MV3-4285F4?logo=googlechrome&logoColor=white)](extension/manifest.json)
[![Android 11+](https://img.shields.io/badge/Android-11%2B-3DDC84?logo=android&logoColor=white)](docs/setup-android.md)
[![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?logo=windows&logoColor=white)](#-quick-start)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
[![100% local](https://img.shields.io/badge/100%25-local-success)](#security-model)

[Quick start](#-quick-start) · [How it works](#-how-it-works) · [Security model](#security-model) · [FAQ](#-faq)

<br>

<img src="assets/demo.png" alt="A Contoso login page asks for a code. The suggestion bar offers the matching Contoso code and masks a Fabrikam code with a phishing warning; a moment later the code is filled in and submitted." width="820">

<sub>The SMS code for <b>Contoso</b> is filled and submitted on <code>login.contoso.com</code>. The <b>Fabrikam</b> code is masked: wrong site.</sub>

</div>

---

## Why

Two-factor codes keep accounts safe, but entering them is a chore: unlock the phone, read six digits, switch back, type, press Enter. Mail codes are worse, because you first have to open a mailbox. Chrome's built-in SMS autofill only works on sites that adopt the WebOTP format, and password managers don't read your mail at all.

**Code Autofill** is a small service on your own PC. It picks up a code the moment it arrives by SMS, Gmail or Outlook.com. If the code belongs to the site in your tab, the Chrome extension fills it in and submits the form. On your phone, the code appears in the keyboard's suggestion strip. Codes live only in memory and are gone after 10 minutes.

## ✨ Features

<table>
<tr>
<td width="33%" valign="top">

**📥 Three sources**<br>
SMS from your Android phone, Gmail via IMAP IDLE (push), and Outlook.com / Hotmail via Microsoft Graph. Mail in the spam folder is checked too.

</td>
<td width="33%" valign="top">

**⚡ Instant fill**<br>
Codes arrive over a WebSocket and are filled into the page. A matching submit button is pressed for you. Works with split single-digit boxes, shadow DOM and React/Vue/Angular inputs.

</td>
<td width="33%" valign="top">

**⌨️ Keyboard strip**<br>
In Chrome, a suggestion bar styled like a mobile keyboard. On Android, fresh codes go to Gboard's suggestion strip, with optional inline Autofill suggestions.

</td>
</tr>
<tr>
<td valign="top">

**🛡️ Origin-bound**<br>
Codes are filled automatically only when they come from the same service as the page in the tab. If a code belongs to a different service, it is masked with a warning.

</td>
<td valign="top">

**✉️ Sender verification**<br>
For email, DMARC/DKIM is checked in the topmost `Authentication-Results` header. A spoofed "From:" line can't trigger an automatic fill.

</td>
<td valign="top">

**🏦 Safe with money**<br>
Codes from banks, payment services and crypto exchanges, plus any message that mentions a TAN or payment, are never submitted automatically.

</td>
</tr>
<tr>
<td valign="top">

**🧠 Smart extraction**<br>
Handles the WebOTP format `@domain #code` and code keywords in many languages. Amounts, dates, phone numbers and order numbers are filtered out.

</td>
<td valign="top">

**🔐 Nothing on disk**<br>
Codes stay in memory for 10 minutes. Secrets are encrypted with Windows DPAPI. Logs never show a code.

</td>
<td valign="top">

**🌍 Works anywhere**<br>
The phone reaches the PC over your home Wi-Fi, or from anywhere through Tailscale. No port forwarding, no third-party relay.

</td>
</tr>
</table>

<div align="center">
  <img src="assets/keyboard-strip.png" alt="Android phone: a code from Gmail appears as a notification and as two chips in the keyboard's suggestion strip, one from the Autofill service and one from the clipboard" width="720">
</div>

## 🧭 How it works

<div align="center">
  <img src="assets/architecture.svg" alt="Architecture: SMS (via the Android app), Gmail (IMAP IDLE) and Outlook.com (Microsoft Graph) feed the companion on your PC, which extracts the code, verifies the sender, maps it to login domains, applies the policy and keeps it in memory for 10 minutes. It pushes codes to the Chrome extension over a loopback WebSocket and to the Android app over long-poll." width="900">
</div>

1. **Receive.** The Android app forwards incoming SMS to the companion. Gmail pushes new mail over IMAP IDLE. Outlook is polled every 20 s.
2. **Extract.** The companion finds the code and works out which service sent it: from the SMS sender name, the verified mail domain, or the WebOTP origin. The [service table](docs/services.md) maps that service to the domains it uses for login.
3. **Decide.** If the code's service matches the site open in the tab, it is filled and submitted. If not, it is only offered as a suggestion.
4. **Speed up.** When you focus a code field in Chrome, the extension sends a *nudge*. Outlook then polls every 3 s for the next 2 minutes, and Gmail checks right away.

The full pipeline, scoring rules and auto-submit decision table are in **[docs/how-it-works.md](docs/how-it-works.md)**.

## 🚀 Quick start

**You need:** Windows 10/11, [Node.js 22+](https://nodejs.org), Chrome 116+, and optionally an Android 11+ phone.

> [!NOTE]
> The setup wizard and the extension's interface are currently in German. The steps below tell you what each prompt expects.

### 1 · Install the companion

```powershell
cd companion
npm install
npm run setup          # tokens, Gmail, Outlook, phone: each step can be skipped
npm start              # run in the foreground
npm run autostart      # or: start hidden at every Windows sign-in, restart on crash
```

To set up a single part later, run `npm run setup -- gmail`, `-- outlook`, `-- phone` or `-- tokens`. Config is stored in `%USERPROFILE%\.code-autofill\config.json`. To remove the autostart task, run `npm run autostart -- -Remove`.

### 2 · Load the Chrome extension

1. Open `chrome://extensions` and turn on **Developer mode**.
2. Click **Load unpacked** and select the `extension/` folder.
3. Open the extension's **Options**. Paste the extension token (`npm run setup -- tokens` prints it) and keep port `47823`.

### 3 · Install the Android app

Install the APK from the [Releases](../../releases) page, or build `android/` in Android Studio. Grant SMS access. Enabling the optional Autofill service adds inline suggestions in the keyboard.

### 4 · Pair the phone

```powershell
npm run setup -- phone
```

If the phone is connected over USB with `adb`, the wizard pairs it on its own using a `codeautofill://pair?url=…&token=…` deep link. Otherwise it prints the server URL and phone token to enter in the app. For the phone to reach the PC, allow the port on **private** networks (run PowerShell as admin):

```powershell
New-NetFirewallRule -DisplayName "Code Autofill" -Direction Inbound -Protocol TCP -LocalPort 47823 -Profile Private -Action Allow
```

That's it. Open any login page that asks for a code and watch it fill itself in.

## 🔌 Source setup

| Source | What you need | Guide |
|---|---|---|
| ✉️ **Gmail** | 2-Step Verification on, a 16-character [app password](https://myaccount.google.com/apppasswords), and *Show in IMAP* enabled for **All Mail** and **Spam**. The companion connects read-only and never marks mail as read. | [docs/setup-gmail.md](docs/setup-gmail.md) |
| ✉️ **Outlook.com / Hotmail** | A free app registration in [Microsoft Entra](https://entra.microsoft.com): *personal Microsoft accounts only*, public client flows on, delegated `Mail.Read` + `offline_access`. You sign in once with a device code. | [docs/setup-outlook.md](docs/setup-outlook.md) |
| 📱 **Android phone** | Android 11+, the Code Autofill app, and pairing via `npm run setup -- phone`. Use your LAN or Tailscale. Third-party SMS forwarders can post to `/api/sms` too, with an optional HMAC signature. | [docs/setup-android.md](docs/setup-android.md) |

<a id="security-model"></a>

## 🛡️ Security model

An autofill tool for 2FA codes must not become a way to phish 2FA codes. These are the rules the code enforces:

- **Origin binding.** A code is filled and submitted automatically only if its service's login domains include the *registrable domain of the top-level tab*. An embedded iframe can't claim a different origin. Only codes younger than 5 minutes are auto-filled.
- **Anti-phishing warning.** If a code clearly belongs to a different service than the current page, it is masked and marked with a warning, and filling it takes two deliberate clicks.
- **Verified mail senders.** Mail codes are auto-submitted only if the topmost `Authentication-Results` header (the one your own provider added) shows DMARC pass or aligned DKIM pass. Freemail senders such as `@gmail.com` never map to a site.
- **Spam means suggestion only.** Codes from the spam folder are never submitted automatically.
- **Money is manual.** Codes from banks, payment services and crypto exchanges, and any message that mentions TAN, payment or transfer, are offered but never auto-submitted.
- **No guessing.** If two services share an SMS sender name, that name is ignored. Numeric short codes don't identify a service.
- **Nothing persisted.** Codes live only in RAM and expire after 10 minutes. Logs show `******` instead of the code.
- **Encrypted secrets.** The Gmail app password and the Microsoft sign-in are protected with Windows DPAPI and can be decrypted only by your Windows user account.
- **Scoped tokens.** Two random tokens, compared in constant time. The extension token works only from loopback and never from a web page origin. LAN clients need the phone token, which is valid only for the phone endpoints.
- **Optional HMAC.** Set `smsHmacSecret` and SMS posts must carry `X-Signature: hex(HMAC-SHA256(body))`.

Found a weakness? Please report it privately as described in [SECURITY.md](SECURITY.md).

## 🌐 Supported services

**78 services built in**, including Microsoft, Google, Apple, Amazon, GitHub, Discord, Steam, PayPal, OpenAI, Anthropic, Cloudflare, plus many German services such as Sparkasse, Deutsche Bahn, ELSTER, DHL and GMX. Each entry maps SMS sender names and mail domains to every domain where the code is valid. A Microsoft code, for example, is accepted on `live.com`, `microsoftonline.com`, `office.com` and more.

Codes from senders that aren't in the table still work. For verified mail, the sender's own domain counts as the login domain. Everything else shows up in the suggestion bar.

Add your own services in `companion/services.local.json` (same format as the built-in table). See the full list in **[docs/services.md](docs/services.md)**.

## ❓ FAQ

<details>
<summary><b>Why not just use Chrome's built-in code autofill?</b></summary>

Chrome's WebOTP fills SMS codes only on sites that use the origin-bound `@domain #code` format, and the desktop version needs a synced Android phone running Chrome. It never reads email. Code Autofill reads that format too, and also handles the much more common plain-text codes. It covers Gmail and Outlook, works on any site with a code field, and offers the code on your phone's keyboard.
</details>

<details>
<summary><b>What about Android 17 holding back OTP SMS?</b></summary>

Android 17 holds SMS that contain one-time codes back from SMS-reading apps for up to three hours. For ordinary code SMS this applies only to apps that target API 37; the Code Autofill app targets API 36, so those keep arriving instantly. SMS in the WebOTP format (`@domain #code`) are held on every Android 17 device. Gmail and Outlook codes are not affected. Details in [docs/setup-android.md](docs/setup-android.md#android-17-otp-sms-hold).
</details>

<details>
<summary><b>Does it work with an iPhone?</b></summary>

There's no iOS app. iOS doesn't let apps read SMS. The Gmail and Outlook sources and the Chrome extension work without any phone. In principle, any tool that can POST a message to `/api/sms` with the phone token can feed the companion. On iOS, that could be a Shortcuts automation. This is untested.
</details>

<details>
<summary><b>Does it send my data anywhere?</b></summary>

No. The companion connects only to the mail providers you set up (`imap.gmail.com`, Microsoft Graph and sign-in), and the phone talks directly to your PC. There is no telemetry, no analytics and no relay server. Codes are never written to disk.
</details>

<details>
<summary><b>Do I need the phone at all?</b></summary>

No. A setup with mail only (Gmail and/or Outlook) plus the Chrome extension is fully supported. Add the phone later for SMS codes and keyboard suggestions.
</details>

<details>
<summary><b>Will it ever submit a bank TAN for me?</b></summary>

No. Banks, payment services and crypto exchanges are marked never-auto, and any message that mentions a TAN, payment or transfer is offered in the suggestion bar only. You always confirm money movements yourself.
</details>

## 🗺️ Roadmap

- [x] SMS, Gmail (IMAP IDLE) and Outlook.com (Graph) sources
- [x] Chrome MV3 extension with auto-fill, auto-submit and suggestion bar
- [x] Origin binding, DMARC/DKIM checks, finance and TAN protection
- [x] DPAPI-encrypted secrets and autostart on Windows
- [ ] Android app release (APK on GitHub Releases)
- [x] Android app in English and German
- [ ] English interface for the setup wizard and the Chrome extension (i18n)
- [ ] QR-code pairing instead of `adb` / manual entry
- [ ] Generic IMAP providers (GMX, WEB.DE, Yahoo, Proton Bridge, …)
- [ ] Microsoft 365 work/school accounts
- [ ] Companion on macOS and Linux (Keychain / libsecret instead of DPAPI)
- [ ] Firefox and Edge add-on builds
- [ ] Chrome Web Store listing

## 📁 Project layout

```
code-autofill/
├── companion/   Node.js service: sources, extraction, matching, HTTP + WebSocket API
├── extension/   Chrome MV3 extension: field detection, filling, suggestion bar
├── android/     Kotlin app: SMS forwarding, keyboard suggestions, Autofill service
├── docs/        Setup guides, how it works, API reference, service list
└── assets/      Logo, screenshots and diagram (HTML sources + render script in assets/src)
```

## 🤝 Contributing

Contributions are welcome. New entries for the service table and extraction test cases help the most. Please read [CONTRIBUTING.md](CONTRIBUTING.md) first, and run the tests before opening a pull request:

```powershell
cd companion
npm test
```

Please never put real codes, phone numbers, email addresses or tokens in issues, tests or screenshots.

## 📄 License

[MIT](LICENSE). Code Autofill is an independent project and is not affiliated with Google, Microsoft or any service listed above.
