# Set up Gmail

> [!TIP]
> **Kurzfassung (DE):** Bestätigung in zwei Schritten einschalten. Unter [myaccount.google.com/apppasswords](https://myaccount.google.com/apppasswords) ein App-Passwort „Code Autofill“ erzeugen. In Gmail unter *Einstellungen > Labels* bei „Alle Nachrichten“ und „Spam“ **„In IMAP anzeigen“** anhaken. Im Ordner `companion` `npm run setup -- gmail` ausführen. Das App-Passwort wird mit Windows DPAPI verschlüsselt gespeichert. Ändert sich dein Google-Passwort, wird das App-Passwort ungültig – dann ein neues erzeugen und Setup wiederholen.

**Time:** about 5 minutes · **You need:** a Google account, the companion installed (`npm install` in `companion/`)

> [!NOTE]
> **Planned for 1.1:** sign in with Google directly in the Android app and the Chrome extension, without an app password. This is not available yet; this guide describes the current setup through the companion.

## How it works

The companion keeps **two read-only IMAP connections** to `imap.gmail.com` open and uses IMAP IDLE, so Gmail pushes new mail within a second or two:

| Connection | Folder | Why |
|---|---|---|
| `gmail/alle` | **All Mail** (`\All`) | Catches mail that your filters archive or label past the inbox. |
| `gmail/spam` | **Spam** (`\Junk`) | Spam is not part of All Mail. Codes found here are only ever **suggested**, never auto-submitted. |

Both folders are opened read-only (`EXAMINE`): nothing is marked as read, moved or deleted. Sent mail and drafts are skipped. On start, the companion catches up on mail from the last 10 minutes. When Chrome detects a code field, the extension sends a *nudge* and the companion forces an immediate check (`NOOP`).

Only the extracted code (plus sender and an 80-character preview) is kept, in RAM, for 10 minutes. Mail content is never written to disk.

## 1. Turn on 2-Step Verification

App passwords only exist when 2-Step Verification is on.

1. Open [myaccount.google.com/security](https://myaccount.google.com/security).
2. Under **How you sign in to Google**, open **2-Step Verification** and turn it on.

## 2. Create an app password

1. Open [myaccount.google.com/apppasswords](https://myaccount.google.com/apppasswords).
2. Enter a name, e.g. `Code Autofill`, and click **Create**.
3. Copy the 16-character password (shown as four groups, `abcd efgh ijkl mnop`). Spaces don't matter — the companion strips them.

> [!NOTE]
> The page is not reachable from the menu on every account; use the direct link. If Google says the setting is not available, see [Troubleshooting](#troubleshooting).

## 3. Show All Mail and Spam in IMAP

IMAP itself is always enabled for personal Gmail accounts. But Gmail hides some system labels from IMAP clients, and the companion needs two of them:

1. In Gmail, open **Settings** (gear icon) > **See all settings** > **Labels**.
2. In the **System labels** list, tick **Show in IMAP** for:
   - **All Mail**
   - **Spam**
3. Scroll down and save if prompted.

The setup in the next step checks this and tells you if a folder is still missing.

## 4. Run the setup

```powershell
cd companion
npm run setup -- gmail
```

The prompts are in German. What they mean:

| Prompt | Enter |
|---|---|
| `Gmail-Adresse:` | Your Gmail address, e.g. `you@gmail.com` |
| `App-Passwort (wird verschlüsselt gespeichert):` | The app password from step 2 (input is masked) |

The setup then signs in once and lists the folders it found:

```text
OK: Gmail verbunden. Alle Nachrichten: [Gmail]/All Mail · Spam: [Gmail]/Spam
```

If either folder shows `FEHLT` (missing), repeat step 3. Folder names are localized (e.g. `[Gmail]/Alle Nachrichten`); the companion finds them by their special-use flag, so any language works.

**Where things are stored**

| What | Where |
|---|---|
| Gmail address, `enabled` flag | `%USERPROFILE%\.code-autofill\config.json` |
| App password | `%USERPROFILE%\.code-autofill\secrets.bin`, encrypted with Windows DPAPI (readable only by your Windows user) |

## 5. Start and verify

```powershell
npm start
```

You should see `[gmail/alle] verbunden: …` and `[gmail/spam] verbunden: …` within a few seconds. From a **different** mail account, send a test mail with a subject like `Your verification code is 482913` (mail you send from the same account carries the *Sent* label and is skipped). The code appears in the Chrome popup and in the log as `[code] gmail … -> ******`.

> [!NOTE]
> A test mail from a freemail address (`@gmail.com`, `@outlook.com`, …) is only **suggested**, never auto-filled: freemail sender domains don't identify a website. That's expected. See [How it works](how-it-works.md#auto-submit-decision-table).

## Troubleshooting

### `AUTHENTICATIONFAILED` / `Invalid credentials`

The log shows `Anmeldung fehlgeschlagen – App-Passwort prüfen (wird bei Passwortänderung ungültig)` (*sign-in failed; check the app password, it becomes invalid when your password changes*).

| Cause | Fix |
|---|---|
| You entered your normal Google password | Use an **app password** (step 2). |
| Typo or wrong account | Re-run `npm run setup -- gmail`. |
| **You changed your Google password** | Google **revokes all app passwords** on a password change. Create a new one and re-run the setup. |
| You deleted the app password, or turned 2-Step Verification off and on | Same: create a new one. |

The companion retries with exponential back-off (from 2 s up to 60 s), so it recovers on its own once the secret is fixed and the companion restarted.

### "The setting you are looking for is not available for your account"

App passwords are unavailable when:

- 2-Step Verification is off,
- 2-Step Verification is set up **only with security keys**,
- the account is enrolled in **Advanced Protection**, or
- it is a **Google Workspace** account whose admin has disabled app passwords or IMAP.

In these cases Gmail cannot be connected with an app password.

### `Ordner \All nicht per IMAP sichtbar`

*Folder `\All` not visible via IMAP.* Repeat [step 3](#3-show-all-mail-and-spam-in-imap) for the folder named in the message, then restart the companion. A missing folder stops only that connection; the other one keeps running.

### Codes arrive late

- Check that both connections show `bereit (IDLE)` (*ready*) in the log.
- Corporate proxies or VPNs sometimes kill long-lived connections; the companion reconnects automatically, but IDLE is only as fast as the network allows.
- Mail that Gmail itself delays (greylisting at the sender) can't be sped up.

### Remove Gmail

Delete the app password at [myaccount.google.com/apppasswords](https://myaccount.google.com/apppasswords) and set `"gmail": { "enabled": false }` in `config.json`.

---

Next: [Outlook](setup-outlook.md) · [Chrome extension](setup-chrome.md) · [Android](setup-android.md)
