# Codehop

**2FA code autofill for Android and Chrome.** Codehop picks up one-time codes from SMS, Gmail and Outlook.com as they arrive and offers them where you sign in: in the keyboard's suggestion strip on Android, and in Chrome on your PC. A code is filled in automatically only on the login domains of the service that sent it, so a phishing page on another domain does not get it.

[Download the latest release](https://github.com/Henner4746/code-autofill/releases/latest) · [Source code on GitHub](https://github.com/Henner4746/code-autofill) · [Privacy policy](privacy.md) · Formerly Code Autofill · MIT License

## What it does

- **Reads codes from SMS, Gmail and Outlook.com.** The Android app recognizes codes in incoming SMS. After you sign in with Google or Microsoft, the app and the Chrome extension read new mail directly from your provider, read-only.
- **Fills them in where they belong.** In Chrome, a code for the site in the active tab is filled in and the form is submitted. On Android, fresh codes appear in the keyboard's suggestion strip.
- **Binds every code to its service.** Codes for a different service than the open page are masked and marked with a warning. Mail codes are trusted only from senders that pass DMARC or aligned DKIM.
- **Never auto-submits risky codes.** Codes from the spam folder, from unverified senders, from banks and payment services, and any message that mentions a TAN or a payment are only offered, never submitted, and on the phone never copied automatically. The app, the extension and the companion apply the same rules.
- **Keeps codes in memory for 10 minutes.** No Codehop account, no Codehop server, no analytics. On the phone, notifications hide the digits on the lock screen and copied codes are cleared from the clipboard when they expire.
- **Stays in sync.** With the optional PC companion, a code used on one device is greyed out on the others.
- **Fits in.** A Material You app with dark mode, a Quick Settings tile and a test code to try it out; a Chrome extension with a keyboard-accessible suggestion bar, a popup with **Fill on this page**, and a per-site switch to fill without submitting. English and German throughout.

<p align="center">
  <img src="https://raw.githubusercontent.com/Henner4746/code-autofill/main/assets/screenshots/03_hero_light.png" alt="Codehop main screen in the light theme: the newest code 739 201 from an SMS shown large with the label Bank or payment code, an expiry bar and a Copy code button; an earlier Amazon code below." width="260">
  <img src="https://raw.githubusercontent.com/Henner4746/code-autofill/main/assets/screenshots/04_hero_dark.png" alt="The same main screen in the dark theme." width="260">
  <br><sub>Android: the newest code, large and ready to copy. This one is a bank code, so it is labeled and not copied automatically.</sub>
</p>

<p align="center">
  <img src="https://raw.githubusercontent.com/Henner4746/code-autofill/main/assets/demo.png" alt="A Contoso login page asks for a code. The suggestion bar offers the matching Contoso code and masks a Fabrikam code with a phishing warning. A moment later the code is filled in and submitted." width="820">
  <br><sub>Chrome: the code for Contoso is filled in on login.contoso.com; a code for another service is masked.</sub>
</p>

<p align="center">
  <img src="https://raw.githubusercontent.com/Henner4746/code-autofill/main/assets/keyboard-strip.png" alt="Android phone: a code from Gmail appears as a notification and as two entries in the keyboard's suggestion strip, one from the autofill service and one from the clipboard." width="720">
  <br><sub>Android: a mail code in the keyboard's suggestion strip.</sub>
</p>

<p align="center">
  <img src="https://raw.githubusercontent.com/Henner4746/code-autofill/main/assets/screenshot-gboard.png" alt="Gboard on Android shows the code 553311 from the clipboard in its suggestion strip above the keys." width="420">
  <br><sub>Android: one tap in Gboard pastes the code.</sub>
</p>

## Install

Each component works on its own. Start with the one you need; the PC companion is optional.

### Phone only: the Android app

1. Download the APK from the [latest release](https://github.com/Henner4746/code-autofill/releases/latest), or add the repository `https://github.com/Henner4746/code-autofill` to [Obtainium](https://github.com/ImranR98/Obtainium) for updates.
2. Grant the SMS and notification permissions when the app asks.
3. Under **Accounts**, sign in with Google or Microsoft to read mail codes too.
4. Optional: expand **Setup** and tap **Send test code**, and add the **Codehop** tile to Quick Settings.

Requires Android 11 or later. Details: [Android setup](setup-android.md).

### On the PC: the Chrome extension

1. Download the extension ZIP from the [latest release](https://github.com/Henner4746/code-autofill/releases/latest) and extract it.
2. Open `chrome://extensions`, turn on **Developer mode**, select **Load unpacked** and choose the extracted folder.
3. In the options, sign in with Google or Microsoft.

Requires Chrome 116 or later; Brave and Microsoft Edge work the same way. To bring SMS codes from the phone into Chrome, add the optional companion on a Windows PC. Details: [Chrome setup](setup-chrome.md).

### Optional: the companion on a Windows PC

The companion is a single program, `codehop-companion.exe`, for Windows 10 or 11; it needs no other runtime.

1. Download `codehop-companion.exe` from the [latest release](https://github.com/Henner4746/code-autofill/releases/latest) and keep it in a folder of your choice.
2. Run `codehop-companion setup` in that folder (in PowerShell: `.\codehop-companion.exe setup`). It prints the token for the extension and offers to set up Gmail, Outlook.com and the phone.
3. Run `codehop-companion` to start it, or `codehop-companion autostart install` to start it at every Windows sign-in.

`codehop-companion doctor` checks the setup without changing anything. Details: [Android setup](setup-android.md#add-your-pc-pair-with-the-companion), [Gmail](setup-gmail.md), [Outlook.com](setup-outlook.md).

## Privacy

Codehop has no server of its own: no Codehop account, no analytics, no advertising. The Android app reads incoming SMS, and the app and the Chrome extension read mail directly from Google or Microsoft with read-only access, only to find one-time codes. All processing happens on your device or, with the optional companion, on your own PC. Codes stay in memory for at most 10 minutes and are never written to disk or sent to anyone. Codehop's use and transfer of information received from Google APIs adheres to the [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy), including the Limited Use requirements.

Read the full [privacy policy](privacy.md).

## Guides

| Guide | Contents |
|---|---|
| [Android setup](setup-android.md) | Sign-in, permissions, autofill service, Quick Settings tile, test code, pairing with the PC companion |
| [Chrome setup](setup-chrome.md) | Installing the extension, sign-in, connecting the companion |
| [Gmail](setup-gmail.md) | Direct sign-in, or the companion with an app password |
| [Outlook.com](setup-outlook.md) | Direct sign-in, or the companion with your own app registration |
| [Use your own OAuth client IDs](own-oauth-client.md) | Your own Google project (no unverified-app warning) and Microsoft app registration |
| [How it works](how-it-works.md) | Architecture, pipeline, origin binding, auto-submit rules, security model |
| [Supported services](services.md) | The service table and local overrides |
| [Companion API](api.md) | HTTP and WebSocket API of the companion, SMS forwarders |

How Codehop compares with Apple's Security Code AutoFill, Google Messages, password managers and other tools: see [How it compares](https://github.com/Henner4746/code-autofill#how-it-compares) in the README.

Questions go to [Discussions](https://github.com/Henner4746/code-autofill/discussions). Security issues: report them privately as described in the [security policy](https://github.com/Henner4746/code-autofill/blob/main/SECURITY.md).

<sub>Codehop is an independent project and is not affiliated with Google, Microsoft or any of the services it supports.</sub>
