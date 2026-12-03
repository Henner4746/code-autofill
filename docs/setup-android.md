# Set up the Android app

> [!TIP]
> **Kurzfassung (DE):** APK installieren. SMS- und Benachrichtigungs-Berechtigung erteilen (bei Sideload auf Android 13+/15+ vorher in den App-Infos über das Drei-Punkte-Menü **„Eingeschränkte Einstellungen zulassen“**). Akku auf **„Nicht eingeschränkt“** stellen. In Google Messages die **RCS-Chats ausschalten**. Am PC `npm run setup -- phone` ausführen (koppelt per USB/adb automatisch oder zeigt Adresse und Token zum Eintippen). Eine Firewall-Regel für Port 47823 anlegen. Unterwegs **Tailscale** nutzen. Optional den Autofill-Dienst aktivieren, dann erscheinen Codes direkt in der Gboard-Vorschlagsleiste. Die App ist auf Deutsch und Englisch verfügbar.

**Time:** about 10 minutes · **You need:** Android 11 or newer, the companion running on your PC, phone and PC on the same network (or both on Tailscale)

## What the app does

| Direction | What happens |
|---|---|
| **Phone to PC** | Incoming SMS are forwarded to the companion (`POST /api/sms`). The companion extracts the code and pushes it to Chrome. |
| **PC to phone** | The app long-polls the companion (`GET /api/wait`) and receives codes from **Gmail and Outlook** as they arrive. |
| **On the phone** | A fresh code is copied to the clipboard, so **Gboard shows it in the suggestion strip** above the keyboard. A notification offers a **Copy** action. Optionally, an **Autofill service** shows codes as inline keyboard suggestions in code fields. |

SMS text is sent to your own PC only. There is no cloud relay.

> [!NOTE]
> **Planned for 1.1:** sign in with Google or Microsoft directly in the Android app, so mail codes reach the phone without the companion, app passwords or your own Microsoft Entra app registration. The companion will then only be needed to get SMS codes into Chrome on the PC. This is not available yet.

<p align="center">
  <img src="../assets/screenshot-gboard.png" width="420" alt="Screenshot: a code delivered from the PC appears as a chip in the Gboard suggestion strip above the keyboard">
  <br><sub>Screenshot (Android 17 emulator, Gboard): a code that arrived at the PC appears in the suggestion strip within seconds. One tap inserts it.</sub>
</p>

## 1. Install the APK

Download the APK from the project's **Releases** page (or build it from `android/`) and open it on the phone. Allow your browser or file manager to **install unknown apps** when Android asks.

## 2. Grant permissions

Open the app and grant what it asks for:

| Permission | Why |
|---|---|
| **SMS** (receive) | Forward incoming code SMS to the PC. |
| **Notifications** (Android 13+) | Show the code notification with its *Copy* action. |

### "Restricted setting" — sideloaded apps on Android 13+ / 15+

Android blocks sensitive permissions for apps installed outside the Play Store. On **Android 13+** this applies to accessibility and notification access; from **Android 15** it also covers **SMS permissions**. If the permission switch is greyed out or you see *"Restricted setting — for your security, this setting is currently unavailable"*:

1. Try to grant the permission once (so Android registers the attempt).
2. Open **Settings > Apps > Code Autofill**.
3. Open the three-dot menu (top right), tap **Allow restricted settings**, and confirm with your PIN or biometrics.
4. Go back to the app and grant the permission again.

The menu entry only appears after step 1.

## 3. Keep it running

Long-polling and SMS forwarding must not be killed in the background.

- **Settings > Apps > Code Autofill > Battery > Unrestricted.**
- On Samsung, Xiaomi, OnePlus and similar, also remove the app from any "sleeping apps" / auto-optimization lists. [dontkillmyapp.com](https://dontkillmyapp.com) has per-vendor steps.

## 4. Turn off RCS chats

Messages that arrive over **RCS** (Google Messages "chat features") are not delivered to apps as SMS, so the app never sees them. Some services send codes over RCS when it is available.

**Google Messages > profile picture > Messages settings > RCS chats > off.**

Codes will then arrive as classic SMS. (You lose RCS features such as typing indicators and high-resolution media.)

## 5. Pair with the PC

On the PC:

```powershell
cd companion
npm run setup -- phone
```

The setup lists your PC's network addresses (home network first; Tailscale addresses start with `100.`). Pick the one the phone can reach. It prints:

```text
Server-Adresse für die App: http://192.168.1.20:47823
Handy-Token: <PHONE_TOKEN>
```

If the companion was bound to `127.0.0.1`, the setup switches it to `0.0.0.0` so the phone can connect. Every request from the network still needs the phone token.

### Option A — automatic via USB (adb)

With [USB debugging](https://developer.android.com/tools/adb#Enabling) enabled and the phone connected, the setup detects it and asks:

```text
Handy per USB gefunden (<device>). App jetzt automatisch koppeln? [J/n]
```

Answer `j` (yes). It opens the app with a pairing link:

```text
codeautofill://pair?url=http%3A%2F%2F192.168.1.20%3A47823&token=<PHONE_TOKEN>
```

You can send the same link manually:

```powershell
adb shell am start -a android.intent.action.VIEW -d "codeautofill://pair?url=http%3A%2F%2F192.168.1.20%3A47823&token=<PHONE_TOKEN>"
```

### Option B — manual

In the app's **Connection to your PC** section (German UI: *Verbindung zum PC*), enter the server address and phone token printed above, then tap **Save & connect**.

## 6. Open the Windows firewall

Windows blocks inbound connections by default. In an **elevated PowerShell** (Run as administrator):

```powershell
New-NetFirewallRule -DisplayName "Code Autofill" -Direction Inbound -Protocol TCP -LocalPort 47823 -Profile Private -Action Allow
```

The rule only applies to **private** networks. Make sure your home Wi-Fi is set to *Private* (**Settings > Network & internet > Wi-Fi > your network > Network profile type**).

Test from the phone's browser: `http://<PC-IP>:47823/health` should return `{"ok":true}`.

## 7. Off your home network: Tailscale

[Tailscale](https://tailscale.com) puts the PC and the phone on a private, encrypted network that works anywhere.

1. Install Tailscale on the PC and the phone; sign in to the same tailnet.
2. Run `npm run setup -- phone` again and pick the `100.x.y.z` address (or use the PC's MagicDNS name in the app).
3. If the Tailscale adapter is classified as a *Public* network, the rule above won't cover it. Add one limited to the Tailscale address range:

   ```powershell
   New-NetFirewallRule -DisplayName "Code Autofill (Tailscale)" -Direction Inbound -Protocol TCP -LocalPort 47823 -RemoteAddress 100.64.0.0/10 -Action Allow
   ```

> [!NOTE]
> The companion speaks plain HTTP. On Tailscale, traffic is encrypted by WireGuard. On your home Wi-Fi, the phone token and codes travel unencrypted inside your LAN — fine for a trusted home network, not for public Wi-Fi. Use Tailscale whenever you're not at home.

## 8. Optional: codes inline in the keyboard (Autofill service)

The clipboard path works with any keyboard that shows recent clipboard items (in Gboard: **Settings > Clipboard > on**). For codes that appear **directly as a keyboard suggestion chip inside code fields**, enable the app's Autofill service:

- **Android 14+:** **Settings > Passwords, passkeys & accounts** (or **Passwords & accounts**) > **Preferred service** / **Autofill service** > **Code Autofill**.
- **Android 11–13:** **Settings > System > Languages & input > Autofill service > Code Autofill**.

Menu names vary by vendor; search Settings for "Autofill".

Inline suggestions need a keyboard that supports them, such as **Gboard**. Android allows only **one** autofill service at a time on most devices — if you rely on your password manager's autofill, skip this step; clipboard suggestions still work.

## Android 17: OTP SMS hold

Android 17 holds back SMS that contain one-time codes from apps that read SMS, to stop OTP hijacking. During the hold (**three hours**), the `SMS_RECEIVED` broadcast is withheld and the SMS database hides the message. Per Google's [Android 17 behavior changes](https://developer.android.com/about/versions/17/behavior-changes-all):

| Message type | Held back from Code Autofill? |
|---|---|
| **WebOTP-format SMS** (`@example.com #123456` on the last line) | **Yes, on every Android 17 device**, regardless of the app's target SDK — the app is not the domain-verified recipient. |
| **Ordinary code SMS** | Only for apps that **target API 37** or higher. |

The Code Autofill app deliberately **targets API 36**, so ordinary code SMS keep arriving instantly on Android 17. Only WebOTP-format SMS are delayed. Exempt apps include the default SMS app and connected-device companion apps. If WebOTP-style codes stop reaching the PC after updating to Android 17 while other SMS still arrive, this is the cause. Codes from **Gmail and Outlook are not affected** — they come from the PC.

## Troubleshooting

| Symptom | Check |
|---|---|
| App can't connect | `http://<PC-IP>:47823/health` in the phone browser. No answer: check the firewall rule, the network profile and the IP address. The app shows *Wrong token*: re-enter the phone token. |
| SMS codes don't arrive on the PC | SMS permission granted? Battery *Unrestricted*? RCS off? Android 17 hold (above)? |
| Mail codes don't arrive on the phone | Is the companion's Gmail/Outlook source running (see the PC log)? Is the app allowed to run in the background? |
| Worked at home, not outside | Use Tailscale (step 7). |
| Pairing link does nothing | Is the app installed and opened at least once? Quote the link as shown above. |

---

Next: [How it works](how-it-works.md) · [API reference](api.md)
