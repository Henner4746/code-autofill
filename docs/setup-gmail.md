# Set up Gmail

> [!TIP]
> **Kurzfassung (DE):** Am einfachsten in der Android-App oder in der Chrome-Erweiterung **„Mit Google anmelden“** wählen. Dann ist weder ein App-Passwort noch der Companion nötig; gelesen wird nur lesend (`gmail.readonly`). Bis Google die App überprüft hat, warnt Google bei der Anmeldung und begrenzt die Zahl der Konten. Lehnt Google die Anmeldung ab, eine eigene Google-Client-ID unter **Erweitert** eintragen oder den Companion nutzen: Bestätigung in zwei Schritten einschalten, unter [myaccount.google.com/apppasswords](https://myaccount.google.com/apppasswords) ein App-Passwort „Codehop“ erzeugen, in Gmail unter *Einstellungen > Labels* bei „Alle Nachrichten“ und „Spam“ **„In IMAP anzeigen“** anhaken und `codehop-companion setup gmail` ausführen. Das App-Passwort wird mit Windows DPAPI verschlüsselt gespeichert. Ändert sich dein Google-Passwort, wird das App-Passwort ungültig – dann ein neues erzeugen und Setup wiederholen.

There are two ways to connect Gmail. Use one of them, not both for the same account.

| | Direct sign-in | Through the companion |
|---|---|---|
| **Where** | Android app and Chrome extension | Companion on a Windows PC |
| **You need** | A Google account | A Google account with 2-Step Verification and an app password, the companion installed |
| **Access** | Gmail API, `gmail.readonly` | IMAP, folders opened read-only (`EXAMINE`) |
| **Speed** | App: every 20 s while the screen is on, every 3 s for 2 minutes after a code field or the app opens, not at all with the screen off. Extension: every 3 s for up to 3 minutes after a page shows a code field. | IMAP IDLE: new mail is pushed within a second or two |
| **Status** | From version 1.2.0; Google verification pending, see the note below | Works |

## Option 1: Direct sign-in

**Time:** 1 minute

- **Android app:** open **Accounts** and tap **Sign in with Google**. See [Android setup](setup-android.md#3-sign-in-with-google-or-microsoft).
- **Chrome extension:** open the options, then under **Accounts** click **Sign in with Google**. See [Chrome setup](setup-chrome.md#2-sign-in-with-google-or-microsoft).

Both read new mail, including Spam, with the read-only scope `gmail.readonly`. Nothing is marked as read, moved or deleted. Codes found in Spam are only suggested, never auto-submitted. To disconnect, sign out in the app or extension and remove access at [myaccount.google.com/permissions](https://myaccount.google.com/permissions).

> [!IMPORTANT]
> From version 1.2.0, the app and the extension use the project's own Google OAuth clients. `gmail.readonly` is a restricted scope, and Google has not yet verified the app. Until it has, Google limits how many accounts can sign in. If Google refuses the sign-in, enter your own Google client ID under **Advanced** (see [Use your own OAuth client IDs](own-oauth-client.md)), or use Option 2.
>
> While the OAuth project used for sign-in has not passed Google's verification, Google shows *"Google hasn't verified this app"*. Tap **Advanced** and then **Go to …** followed by the app name shown there.

## Option 2: Through the companion

**Time:** about 5 minutes · **You need:** a Google account, the companion installed (`codehop-companion.exe` from the [latest release](https://github.com/Henner4746/code-autofill/releases/latest))

### How it works

The companion keeps **two read-only IMAP connections** to `imap.gmail.com` open and uses IMAP IDLE, so Gmail pushes new mail within a second or two:

| Connection | Folder | Why |
|---|---|---|
| `gmail/all` | **All Mail** (`\All`) | Catches mail that your filters archive or label past the inbox. |
| `gmail/spam` | **Spam** (`\Junk`) | Spam is not part of All Mail. Codes found here are only ever **suggested**, never auto-submitted. |

Both folders are opened read-only (`EXAMINE`): nothing is marked as read, moved or deleted. Sent mail and drafts are skipped. On start, the companion catches up on mail from the last 10 minutes. When Chrome detects a code field, the extension sends a *nudge* and the companion forces an immediate check (`NOOP`).

Only the extracted code, the sender and the matched service are kept, in RAM, for 10 minutes. Mail content is never written to disk.

### 1. Turn on 2-Step Verification

App passwords only exist when 2-Step Verification is on.

1. Open [myaccount.google.com/security](https://myaccount.google.com/security).
2. Under **How you sign in to Google**, open **2-Step Verification** and turn it on.

### 2. Create an app password

1. Open [myaccount.google.com/apppasswords](https://myaccount.google.com/apppasswords).
2. Enter a name, e.g. `Codehop`, and click **Create**.
3. Copy the 16-character password (shown as four groups, `abcd efgh ijkl mnop`). Spaces don't matter — the companion strips them.

> [!NOTE]
> The page is not reachable from the menu on every account; use the direct link. If Google says the setting is not available, see [Troubleshooting](#troubleshooting).

### 3. Show All Mail and Spam in IMAP

IMAP itself is always enabled for personal Gmail accounts. But Gmail hides some system labels from IMAP clients, and the companion needs two of them:

1. In Gmail, open **Settings** (gear icon) > **See all settings** > **Labels**.
2. In the **System labels** list, tick **Show in IMAP** for:
   - **All Mail**
   - **Spam**
3. Scroll down and save if prompted.

The setup in the next step checks this and tells you if a folder is still missing.

### 4. Run the setup

```powershell
codehop-companion setup gmail
```

Run the commands in the folder that holds `codehop-companion.exe`. In PowerShell, write `.\codehop-companion.exe setup gmail` unless that folder is on your `PATH`.

The prompts are in English, or in German when the system locale is German (set `CODEHOP_LANG=en` to force English):

| Prompt | Enter |
|---|---|
| `Gmail address:` | Your Gmail address, e.g. `you@gmail.com` |
| `App password (stored encrypted):` | The app password from step 2 (input is masked) |

The setup then signs in once and lists the folders it found:

```text
OK: Gmail connected. All Mail: [Gmail]/All Mail - Spam: [Gmail]/Spam
```

If either folder shows `MISSING`, repeat step 3. Folder names are localized (e.g. `[Gmail]/Alle Nachrichten`); the companion finds them by their special-use flag, so any language works.

**Where things are stored**

| What | Where |
|---|---|
| Gmail address, `enabled` flag | `%USERPROFILE%\.code-autofill\config.json` |
| App password | `%USERPROFILE%\.code-autofill\secrets.bin`, encrypted with Windows DPAPI (readable only by your Windows user) |

### 5. Start and verify

```powershell
codehop-companion
```

You should see `[gmail/all] connected: …` and `[gmail/spam] connected: …` within a few seconds. From a **different** mail account, send a test mail with a subject like `Your verification code is 482913` (mail you send from the same account carries the *Sent* label and is skipped). The code appears in the Chrome popup and in the log as `[code] gmail … -> 48••••`: the log shows only the first two characters, so neither the code nor its length can be read from it. `codehop-companion doctor` checks the configuration, the stored app password and whether Gmail is reachable, without changing anything.

> [!NOTE]
> A test mail from a freemail address (`@gmail.com`, `@outlook.com`, …) is only **suggested**, never auto-filled: freemail sender domains don't identify a website. That's expected. See [How it works](how-it-works.md#auto-submit-decision-table).

## Troubleshooting

The entries below apply to the companion. For direct sign-in, see the troubleshooting sections of the [Android](setup-android.md#troubleshooting) and [Chrome](setup-chrome.md#troubleshooting) guides.

### `AUTHENTICATIONFAILED` / `Invalid credentials`

The log shows `Sign-in failed - check the app password (it stops working when the Google password changes)`.

| Cause | Fix |
|---|---|
| You entered your normal Google password | Use an **app password** (step 2). |
| Typo or wrong account | Re-run `codehop-companion setup gmail`. |
| **You changed your Google password** | Google **revokes all app passwords** on a password change. Create a new one and re-run the setup. |
| You deleted the app password, or turned 2-Step Verification off and on | Same: create a new one. |

The companion retries with exponential back-off (from 2 s up to 60 s), so it recovers on its own once the secret is fixed and the companion restarted.

### "The setting you are looking for is not available for your account"

App passwords are unavailable when:

- 2-Step Verification is off,
- 2-Step Verification is set up **only with security keys**,
- the account is enrolled in **Advanced Protection**, or
- it is a **Google Workspace** account whose admin has disabled app passwords or IMAP.

In these cases Gmail cannot be connected with an app password. Direct sign-in (Option 1) may still work, unless a Workspace admin also blocks third-party app access.

### `Folder \All is not visible over IMAP`

Repeat [step 3](#3-show-all-mail-and-spam-in-imap) for the folder named in the message, then restart the companion. A missing folder stops only that connection; the other one keeps running.

### Codes arrive late

- Check that both connections show `ready (IDLE)` in the log.
- Corporate proxies or VPNs sometimes kill long-lived connections; the companion reconnects automatically, but IDLE is only as fast as the network allows.
- Mail that Gmail itself delays (greylisting at the sender) can't be sped up.

### Remove Gmail

Delete the app password at [myaccount.google.com/apppasswords](https://myaccount.google.com/apppasswords) and set `"gmail": { "enabled": false }` in `config.json`.

---

Next: [Outlook](setup-outlook.md) · [Chrome extension](setup-chrome.md) · [Android](setup-android.md)
