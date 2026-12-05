# Set up the Android app

> [!TIP]
> **Kurzfassung (DE):** APK installieren. SMS- und Benachrichtigungs-Berechtigung erteilen (bei Sideload auf Android 13+/15+ vorher in den App-Infos über das Drei-Punkte-Menü **„Eingeschränkte Einstellungen zulassen“**). Unter **Konten** mit Google oder Microsoft anmelden; die App liest dann Gmail und Outlook.com selbst, nur lesend. Google warnt bis zur abgeschlossenen App-Überprüfung, dass die App nicht überprüft ist (**Erweitert** > **Weiter zu …**). Lehnt Google die Anmeldung ab: eigene Google-Client-ID unter **Erweitert** eintragen oder Gmail über den Companion auf dem PC lesen. Akku auf **„Nicht eingeschränkt“** stellen. In Google Messages die **RCS-Chats ausschalten**. Optional den Autofill-Dienst aktivieren und die Schnelleinstellungs-Kachel **Codehop** hinzufügen. Mit **Testcode senden** in der Einrichtungsliste lässt sich alles ausprobieren. Der PC ist optional: Nur wer SMS-Codes auch in Chrome am PC haben will, koppelt die App mit dem Companion (`codehop-companion setup phone`, Firewall-Regel für Port 47823, unterwegs Tailscale).

**Time:** about 5 minutes, plus 10 minutes if you add the PC companion · **You need:** Android 11 or newer, a Google account or a personal Microsoft account. The companion on a Windows PC is optional.

## What the app does

| Path | What happens |
|---|---|
| **SMS** | Incoming SMS are read on the phone and the code is offered right away. |
| **Mail, direct sign-in** | After you sign in under **Accounts**, the app reads Gmail and Outlook.com itself, read-only: every 3 seconds for 2 minutes when a code is expected (a code field asks for autofill, you open the app, tap its notification or the Quick Settings tile), every 20 seconds while the screen is on, and not at all while the screen is off. |
| **Main screen** | The newest code is shown large, grouped for reading, with its service, source, age, a trust label, an expiry bar and one **Copy code** button. Earlier codes of the last 10 minutes are listed below. The screen follows your wallpaper colors on Android 12 and later and the system's dark mode. |
| **On the phone** | A fresh, trusted code is copied to the clipboard, so **Gboard shows it in the suggestion strip** above the keyboard. A notification shows the code; tapping it or its **Copy** action copies it. Optionally, an **Autofill service** shows codes as inline keyboard suggestions in code fields, and a **Quick Settings tile** copies the newest code. |
| **Codes to check** | Codes from spam, from unverified mail senders, and bank, payment or TAN codes are never copied automatically or offered above the keyboard. They appear silently, with a label, on the *Codes to check* notification channel and in the app, and you copy them with a tap. These are the same rules the companion and the Chrome extension use. |
| **With the PC companion (optional)** | SMS that contain a code are also forwarded to the companion, which fills them into Chrome on the PC. The app receives mail codes that the companion reads. A code used on one device (filled in Chrome, copied on the phone) is greyed out on the others, its notification is removed and the phone's clipboard is cleared. |

Mail is read directly from Google or Microsoft; SMS go only to your own PC, and only SMS that contain a code, and only if you pair the app with the companion. There is no Codehop server and no cloud relay.

<p align="center">
  <img src="https://raw.githubusercontent.com/Henner4746/code-autofill/main/assets/screenshots/03_hero_light.png" width="300" alt="Codehop main screen in the light theme: the newest code 739 201 from an SMS shown large with the label Bank or payment code, an expiry bar and a Copy code button; an earlier Amazon code below; setup shows All set.">
  <img src="https://raw.githubusercontent.com/Henner4746/code-autofill/main/assets/screenshots/04_hero_dark.png" width="300" alt="The same main screen in the dark theme.">
  <br><sub>The main screen in the light and dark theme. The newest code is a bank code, so it is labeled and not copied automatically.</sub>
</p>

<p align="center">
  <img src="https://raw.githubusercontent.com/Henner4746/code-autofill/main/assets/screenshot-gboard.png" width="420" alt="Screenshot: a code appears as a chip in the Gboard suggestion strip above the keyboard">
  <br><sub>Screenshot (Android 17 emulator, Gboard): a new code appears in the suggestion strip within seconds. One tap inserts it.</sub>
</p>

## 1. Install the APK

Download the APK from the project's [Releases](https://github.com/Henner4746/code-autofill/releases/latest) page, or build it from `android/` (the build also compiles the app's Rust library and needs Rust and `cargo-ndk`; see the [codehop-android README](https://github.com/Henner4746/code-autofill/blob/main/rust/crates/codehop-android/README.md)), and open it on the phone. Allow your browser or file manager to **install unknown apps** when Android asks.

### Updates

The APK from the Releases page updates itself:

- About an hour after it was installed or updated, and then about once a day, Android lets it ask GitHub for the latest release: preferably over Wi-Fi (on mobile data only when there was no successful check for three days) and not while the battery is low.
- A newer version is downloaded in the background and accepted only when the release's `update.json` is signed with the Codehop update key built into the app and the APK has exactly the size and SHA-256 listed there. Anything else is deleted.
- Then the notification **Codehop X.Y.Z is ready** appears (channel *Updates*). Tap it: the first time, Android asks you to allow Codehop to **install unknown apps** (turn on **Allow from this source**, then go back); then Android shows its own **Update this app?** prompt. Android installs the update only if it is signed with the same key as the installed app, and your codes, sign-ins, pairing and settings stay. Google Play Protect may offer to scan the app first.
- **Advanced > Updates** shows the installed version, when it last checked and what it found. **Check for updates** checks right away (and becomes **Install X.Y.Z** when an update is ready); **Check for updates automatically** turns the daily check off.

The update check sends GitHub nothing but the app's version (see the [privacy policy](privacy.md)). Builds from F-Droid and debug builds you make yourself do not have it: F-Droid updates its own builds, and a build signed with another key could not install the release anyway.

If you prefer [Obtainium](https://github.com/ImranR98/Obtainium), add the repository URL `https://github.com/Henner4746/code-autofill` there; it installs the same APK, so you can turn off **Check for updates automatically**.

## 2. Grant permissions

Open the app. The **Setup** checklist lists what is still missing, with an **Allow** or **Set up** button for each step, and collapses to **All set** when everything is done:

| Permission | Why |
|---|---|
| **SMS** (receive) | Recognize codes in incoming SMS and, if paired, forward SMS that contain a code to the PC. |
| **Notifications** (Android 13+) | Show the code notification with its *Copy* action. |
| **Stay active in the background** | Ask Android to exempt the app from battery optimization, so mail codes are not delayed. |

If Android refuses the SMS permission, the checklist adds a step **Allow restricted settings** with a shortcut to the app info (see below).

### "Restricted setting": sideloaded apps on Android 13+ and 15+

Android blocks sensitive permissions for apps installed outside the Play Store. On **Android 13+** this applies to accessibility and notification access; from **Android 15** it also covers **SMS permissions**. If the permission switch is greyed out or you see *"Restricted setting — for your security, this setting is currently unavailable"*:

1. Try to grant the permission once (so Android registers the attempt).
2. Open **Settings > Apps > Codehop**.
3. Open the three-dot menu (top right), tap **Allow restricted settings**, and confirm with your PIN or biometrics.
4. Go back to the app and grant the permission again.

The menu entry only appears after step 1.

## 3. Sign in with Google or Microsoft

In the app's **Accounts** section (German UI: *Konten*), tap **Sign in with Google** or **Sign in with Microsoft**. The sign-in page opens in your browser; confirm there and you return to the app.

| Provider | Accounts | Access requested |
|---|---|---|
| Google | Gmail accounts | `gmail.readonly`, plus your email address to show which account is signed in |
| Microsoft | Personal accounts (Outlook.com, Hotmail, Live, MSN) | `Mail.Read` and `offline_access`, plus your email address |

Sign-in uses OAuth 2.0 with PKCE in the browser (AppAuth). It does not need Google Play Services. The tokens are stored on the phone, encrypted with AES-256-GCM under a key held in the Android Keystore. Nothing is marked as read, moved or deleted. To disconnect, tap **Sign out**, and revoke access in your [Google account](https://myaccount.google.com/permissions) or [Microsoft account](https://account.live.com/consent/Manage).

Spam is checked as well (Gmail *Spam*, Outlook *Junk Email*).

> [!IMPORTANT]
> **Google verification is pending.** From version 1.2.0, the app uses the project's own public OAuth clients for Google and Microsoft. Read access to Gmail is a restricted scope, and Google has not yet verified the app. Until it has:
>
> - Google shows *"Google hasn't verified this app"*. Tap **Advanced** and then **Go to …** followed by the app name shown there.
> - Google limits how many accounts can sign in. If Google refuses the sign-in, enter your own client ID under **Advanced > Own client IDs > Google client ID** (see [Use your own OAuth client IDs](own-oauth-client.md)), or use the [PC companion](#add-your-pc-pair-with-the-companion), which reads Gmail with an app password and delivers the codes to the phone.
>
> A client ID entered under **Advanced** takes precedence over the built-in one, for Google and for Microsoft.

## 4. Keep it running

Mail checks and, with the companion, the connection to the PC must not be stopped in the background.

- **Settings > Apps > Codehop > Battery > Unrestricted.**
- On Samsung, Xiaomi, OnePlus and similar, also remove the app from any "sleeping apps" / auto-optimization lists. [dontkillmyapp.com](https://dontkillmyapp.com) has per-vendor steps.

## 5. Turn off RCS chats

Messages that arrive over **RCS** (Google Messages "chat features") are not delivered to apps as SMS, so the app never sees them. Some services send codes over RCS when it is available.

**Google Messages > profile picture > Messages settings > RCS chats > off.**

Codes will then arrive as classic SMS. (You lose RCS features such as typing indicators and high-resolution media.)

## 6. Optional: codes inline in the keyboard (Autofill service)

The clipboard path works with any keyboard that shows recent clipboard items (in Gboard: **Settings > Clipboard > on**). For codes that appear **directly as a keyboard suggestion chip inside code fields**, enable the app's Autofill service:

- **Android 14+:** **Settings > Passwords, passkeys & accounts** (or **Passwords & accounts**) > **Preferred service** / **Autofill service** > **Codehop**.
- **Android 11–13:** **Settings > System > Languages & input > Autofill service > Codehop**.

Menu names vary by vendor; search Settings for "Autofill".

Inline suggestions need a keyboard that supports them, such as **Gboard**. Android allows only **one** autofill service at a time on most devices — if you rely on your password manager's autofill, skip this step; clipboard suggestions still work. The **Suggestions in the keyboard strip** step in the app's **Setup** checklist opens the right settings page.

## 7. Optional: Quick Settings tile

Pull down the Quick Settings panel, tap the pencil (**Edit**) and drag the **Codehop** tile into the active tiles.

- When a fresh, trusted code is waiting, the tile shows its service and age, never the digits. A tap copies the code (marked as sensitive and cleared from the clipboard when it expires) and checks mail for a follow-up code.
- Without such a code, the tile reads **Tap to check mail** and a tap starts a mail check right away.
- Spam, unverified, bank and TAN codes never appear on the tile; copy them in the app or from their notification.

The tile needs no extra permission.

## 8. Try it: send a test code

Expand **Setup** on the main screen and tap **Send** next to **Send test code**. The app shows the dummy code `000 000` the way a real code arrives: as a notification, in the keyboard strip and on the Quick Settings tile. The test code never leaves the phone and is not forwarded to a paired PC.

## Add your PC: pair with the companion

This part is optional. Pair the app with the companion (`codehop-companion.exe`, from the [latest release](https://github.com/Henner4746/code-autofill/releases/latest)) on your Windows PC if you want SMS codes from the phone to be filled in Chrome on the PC, or if you use the companion's own Gmail and Outlook sources instead of direct sign-in. The pairing settings are under **Advanced** in the app.

### 1. Run the pairing setup

On the PC:

```powershell
codehop-companion setup phone
```

Run the command in the folder that holds `codehop-companion.exe`. In PowerShell, write `.\codehop-companion.exe setup phone` unless that folder is on your `PATH`.

The setup lists only the addresses the app accepts: your PC's private LAN addresses (home network first) and Tailscale addresses (they start with `100.`). Pick the one the phone can reach. It prints:

```text
Server address for the app: http://192.168.1.20:47823
Phone token: <PHONE_TOKEN>
```

If the PC has no such address, the setup says so and does not build a pairing link the app would refuse. The prompts are in English, or in German when the system locale is German.

If the companion was bound to `127.0.0.1`, the setup switches it to `0.0.0.0` so the phone can connect. Every request from the network still needs the phone token.

#### Option A — automatic via USB (adb)

With [USB debugging](https://developer.android.com/tools/adb#Enabling) enabled and the phone connected, the setup detects it and asks:

```text
Phone found over USB (<device>). Pair the app automatically now? [Y/n]
```

Answer `y` (yes). It opens the app with a pairing link:

```text
codeautofill://pair?url=http%3A%2F%2F192.168.1.20%3A47823&token=<PHONE_TOKEN>
```

You can send the same link manually:

```powershell
adb shell am start -a android.intent.action.VIEW -d "codeautofill://pair?url=http%3A%2F%2F192.168.1.20%3A47823&token=<PHONE_TOKEN>"
```

The app shows the address and asks you to confirm before it pairs. It accepts only addresses on your own network: loopback, private LAN ranges, the Tailscale range `100.64.0.0/10` and local or Tailscale host names. A link that points anywhere else is refused, so a link from a web page or another app cannot redirect your SMS codes.

#### Option B — manual

Open **Advanced** in the app. In the **Connection to your PC** section (German UI: *Verbindung zum PC*), enter the server address and phone token printed above, then tap **Save & connect**.

### 2. Open the Windows firewall

Windows blocks inbound connections by default. In an **elevated PowerShell** (Run as administrator):

```powershell
New-NetFirewallRule -DisplayName "Codehop companion" -Direction Inbound -Protocol TCP -LocalPort 47823 -Profile Private -Action Allow
```

If you created the rule under its old name `Code Autofill`, `codehop-companion autostart install` in an elevated PowerShell renames it to `Codehop companion` (and the scheduled task to `Codehop`); you do not need a second rule.

The rule only applies to **private** networks. Make sure your home Wi-Fi is set to *Private* (**Settings > Network & internet > Wi-Fi > your network > Network profile type**).

Test from the phone's browser: `http://<PC-IP>:47823/health` should return `{"ok":true,"version":"2.0.0"}` (the companion's version).

### 3. Off your home network: Tailscale

[Tailscale](https://tailscale.com) puts the PC and the phone on a private, encrypted network that works anywhere.

1. Install Tailscale on the PC and the phone; sign in to the same tailnet.
2. Run `codehop-companion setup phone` again and pick the `100.x.y.z` address (or use the PC's MagicDNS name in the app).
3. If the Tailscale adapter is classified as a *Public* network, the rule above won't cover it. Add one limited to the Tailscale address range:

   ```powershell
   New-NetFirewallRule -DisplayName "Codehop companion (Tailscale)" -Direction Inbound -Protocol TCP -LocalPort 47823 -RemoteAddress 100.64.0.0/10 -Action Allow
   ```

> [!NOTE]
> The companion speaks plain HTTP. On Tailscale, traffic is encrypted by WireGuard. On your home Wi-Fi, the phone token and codes travel unencrypted inside your LAN — fine for a trusted home network, not for public Wi-Fi. Use Tailscale whenever you're not at home.

## Android 17: OTP SMS hold

Android 17 holds back SMS that contain one-time codes from apps that read SMS, to stop OTP hijacking. During the hold (**three hours**), the `SMS_RECEIVED` broadcast is withheld and the SMS database hides the message. Per Google's [Android 17 behavior changes](https://developer.android.com/about/versions/17/behavior-changes-all):

| Message type | Held back from Codehop? |
|---|---|
| **WebOTP-format SMS** (`@example.com #123456` on the last line) | **Yes, on every Android 17 device**, regardless of the app's target SDK — the app is not the domain-verified recipient. |
| **Ordinary code SMS** | Only for apps that **target API 37** or higher. |

The app therefore deliberately **targets API 36**, so ordinary code SMS keep arriving instantly on Android 17. Only WebOTP-format SMS are delayed. Exempt apps include the default SMS app and connected-device companion apps. If WebOTP-style codes stop arriving after updating to Android 17 while other SMS still arrive, this is the cause. Codes from **Gmail and Outlook are not affected**: they are read from the mailbox, not from SMS.

## Troubleshooting

| Symptom | Check |
|---|---|
| Google warns *Google hasn't verified this app* or refuses the sign-in | Google's verification of the app is pending. Continue with **Advanced > Go to …**, or enter your own client ID under **Advanced**, or use the companion (see [step 3](#3-sign-in-with-google-or-microsoft)). |
| *Sign in to Google/Microsoft again* notification | The sign-in expired or was revoked. Only that account is paused, and the app asks once. Tap the notification, or **Sign in again** under **Accounts**. A temporary network or server error does not ask you to sign in; the account shows *Error, retrying* instead. |
| A code appears but is not copied and not offered above the keyboard | It comes from spam, from an unverified mail sender, or from a bank or payment service. Check the sender, then tap **Copy code**. |
| Nothing seems to happen | Expand **Setup** and tap **Send test code**: the dummy code `000 000` should appear as a notification and in the keyboard strip. |
| Mail codes don't arrive on the phone | Signed in under **Accounts**? Battery *Unrestricted*? With the companion: is its Gmail/Outlook source running (see the PC log)? |
| SMS codes don't arrive | SMS permission granted? Battery *Unrestricted*? RCS off? Android 17 hold (above)? |
| App can't connect to the PC | `http://<PC-IP>:47823/health` in the phone browser. No answer: check the firewall rule, the network profile and the IP address, or run `codehop-companion doctor` on the PC. The app shows *Wrong token*: re-enter the phone token. |
| Worked at home, not outside | Use Tailscale (see [above](#3-off-your-home-network-tailscale)). |
| Pairing link is refused | The address is not on your own network. Use the LAN or Tailscale address that `codehop-companion setup phone` prints. |
| Pairing link does nothing | Is the app installed and opened at least once? Quote the link as shown above. |
| **Advanced > Updates** says *GitHub is busy* | GitHub allows 60 requests an hour per address without sign-in, shared by every device behind your router. The app tries again with the next daily check, or tap **Check for updates** later. |
| Tapping **Codehop X.Y.Z is ready** does nothing or says Codehop may not install apps | Allow it under **Settings > Apps > Codehop > Install unknown apps**, then tap the notification or **Install X.Y.Z** under **Advanced** again. |

---

Next: [Chrome extension](setup-chrome.md) · [How it works](how-it-works.md) · [API reference](api.md)
