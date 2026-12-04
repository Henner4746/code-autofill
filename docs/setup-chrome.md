# Set up the Chrome extension

> [!TIP]
> **Kurzfassung (DE):** `chrome://extensions` öffnen, **Entwicklermodus** einschalten, **Entpackte Erweiterung laden** wählen und den Ordner `extension/` auswählen. Die Einstellungsseite öffnet sich automatisch: dort unter **Konten** mit Google oder Microsoft anmelden. Die Erweiterung liest dann selbst neue Mails, sobald eine Seite ein Code-Feld zeigt. Bis Google die App überprüft hat, warnt Google bei der Anmeldung, dass die App nicht überprüft ist. Lehnt Google die Anmeldung ab: unter **Erweitert** eine eigene Google-Client-ID eintragen oder Gmail über den Companion lesen. Der Companion auf dem PC ist optional und nur für SMS-Codes vom Handy nötig (oder für Gmail per App-Passwort und Outlook mit eigener App-Registrierung): unter **Erweitert** den Erweiterungs-Token aus `npm run setup -- tokens` eintragen.

**Time:** 2 minutes · **You need:** Chrome 116 or newer, and a Google account or a personal Microsoft account. The companion on the same PC is optional.

## How the extension gets codes

| Path | What happens |
|---|---|
| **Direct sign-in** | After you sign in under **Konten** (*accounts*), the extension reads Gmail and Outlook.com itself, read-only. It checks only while a page shows a code field: every 3 seconds for up to 3 minutes, including mail from the last 5 minutes. |
| **Companion (optional)** | The extension connects to the companion on this PC over a loopback WebSocket and receives codes from SMS forwarded by your phone, and from the companion's own Gmail and Outlook sources. |

Both paths can be active at the same time. Either way, the same rules decide whether a code is filled and submitted automatically; see [How it works](how-it-works.md#auto-submit-decision-table).

## 1. Load the extension

1. Download the extension ZIP from the [latest release](https://github.com/Henner4746/code-autofill/releases/latest) and extract it, or use the repository's **`extension/`** folder.
2. Open `chrome://extensions`.
3. Turn on **Developer mode** (top right).
4. Click **Load unpacked** and select the folder.
5. Pin **Codehop** from the puzzle-piece menu so you can see its badge.

The options page opens automatically on first install.

> [!NOTE]
> Chrome may show a banner about developer-mode extensions on startup. That is normal for unpacked extensions.

The extension has a fixed ID (`ejmfiboikpnhbgfejgecdomlmmckoemb`), set by the public key in its manifest. Sign-in depends on it, so it stays the same however the extension is installed.

## 2. Sign in with Google or Microsoft

In the options page (if it is closed, right-click the icon and choose **Options**), under **Konten**:

| Account | Button | Access requested |
|---|---|---|
| **Gmail** | **Mit Google anmelden** (*sign in with Google*) | `gmail.readonly`, plus your email address |
| **Outlook.com / Hotmail** | **Mit Microsoft anmelden** (*sign in with Microsoft*) | `Mail.Read` and `offline_access`, plus your email address. Personal Microsoft accounts only. |

Sign-in runs in a Chrome window through `chrome.identity`. Google uses the implicit flow: the access token lasts about an hour and is renewed silently while Chrome is signed in to Google. Microsoft uses the authorization code flow with PKCE: its refresh token lasts 24 hours and the extension renews it silently while Chrome is signed in to Microsoft. Access tokens are kept in `chrome.storage.session` (memory only); the account and the Microsoft refresh token are kept in `chrome.storage.local`. When a sign-in can no longer be renewed, the icon shows a red **!** and a notification asks you to sign in again.

> [!IMPORTANT]
> **Google verification is pending.** From version 1.2.0, the extension uses the project's own public OAuth clients for Google and Microsoft. Read access to Gmail is a restricted scope, and Google has not yet verified the app. Until it has, Google warns that the app is unverified (select **Advanced** and then **Go to …** to continue) and limits how many accounts can sign in. If Google refuses the sign-in, enter your own Google client ID under **Erweitert > Eigene OAuth-Client-IDs** (*advanced > own OAuth client IDs*; the page shows the redirect URL to register; see [Use your own OAuth client IDs](own-oauth-client.md)), or read Gmail through the [companion](#3-optional-connect-the-companion). A client ID entered there takes precedence over the built-in one.

## 3. Optional: connect the companion

Skip this step if you only use direct sign-in. You need the companion for SMS codes from your Android phone, or if you prefer Gmail with an app password and Outlook with your own app registration ([Gmail](setup-gmail.md), [Outlook](setup-outlook.md)).

The extension authenticates to the companion with its own token. Print it with:

```powershell
cd companion
npm run setup -- tokens
```

```text
=== Chrome-Erweiterung ===
Erweiterungs-Token (in den Einstellungen der Erweiterung eintragen):
  <EXTENSION_TOKEN>
Port: 47823
```

In the options page, open **Erweitert > Code-Dienst auf dem PC** (*advanced > code service on the PC*):

| Setting | Default | Meaning |
|---|---|---|
| **Erweiterungs-Token** (*extension token*) | — | Paste the token from above. |
| **Port** | `47823` | Must match `port` in `config.json`. |

Click **Speichern** (*save*). Within a few seconds the status line should report that the code service on the PC is connected.

> [!IMPORTANT]
> The extension token is accepted **only from this PC** (loopback) and only from a `chrome-extension://` origin. A website can't use it, and neither can another device on your network. The phone has its own, separate token.

## 4. Behavior setting

| Setting | Default | Meaning |
|---|---|---|
| **Auf passender Seite automatisch einfügen und absenden** (*auto-fill and submit on the matching page*) | on | Off = a matching, trusted code is still **filled** automatically, but you press the button yourself. |

## What you'll see

**Popup.** Click the icon to see recent codes (newest first) with service, source (SMS / Gmail / Outlook) and age. Click a code to copy it (*Kopieren*). Used codes are dimmed. Codes expire after 10 minutes. The status dot is **green** when at least one source is available (a signed-in account or the companion).

**Automatic fill.** When a page has a code field and a fresh code (< 5 min) arrives that is trusted for *this* site, the extension fills it and — if enabled — submits. A short confirmation appears under the field: `Code von Microsoft eingefügt und bestätigt` (*code from Microsoft filled and confirmed*).

**Suggestion bar.** Otherwise, a dark strip appears below the focused field, styled like a phone keyboard's suggestion row. Up to four codes, one click to fill:

| Chip | Meaning |
|---|---|
| **blue** | The code's service matches this site. |
| **dark grey** | Origin unknown (e.g. SMS from a number, mail from a freemailer). |
| **orange, masked** `••••13`, labelled *Achtung* | The code belongs to a **different** service than this site. First click reveals it, second click fills it. This is a phishing guard: a fake login page can't get your Microsoft code with one careless click. |

Press **×** to hide the bar for 60 seconds.

**Notifications.** Each new code also triggers a silent Chrome notification — handy when no code field is open. If you share your screen often, turn these off under **Windows Settings > System > Notifications > Google Chrome** or in `chrome://settings/content/notifications`.

## What the extension can detect

- Inputs with `autocomplete="one-time-code"`, and inputs whose name, id, label, placeholder or `aria-label` suggest a code (many languages), with filters for ZIP, coupon, card, phone and similar fields.
- **Split code boxes** (4–8 single-character inputs) — filled via a paste event first, then digit by digit.
- Fields in **open shadow DOM** and in iframes.
- React, Angular and Vue forms: values are set through the native setter with real `input`/`change` events.

Matching always uses the **top-level page** of the tab. A Microsoft login embedded in an iframe on some other site does **not** count as Microsoft.

## Permissions explained

| Permission | Why |
|---|---|
| `storage` | Accounts, settings, and the in-memory session store for access tokens and recent codes. |
| `identity` | Sign in with Google or Microsoft in a Chrome window. |
| `tabs` | Read the top-level URL of a tab to decide whether a code matches. |
| `alarms` | Keep the connection to the companion and renew the Microsoft sign-in when Chrome suspends the service worker. |
| `notifications` | The "new code" and "sign in again" notifications. |
| `https://gmail.googleapis.com/*`, `https://graph.microsoft.com/*`, `https://login.microsoftonline.com/*` | Read mail after sign-in and renew Microsoft tokens. |
| `http://127.0.0.1/*`, `http://localhost/*` | Talk to the optional companion on this PC. |
| Content script on all `http(s)` pages | Detect code fields. It reads form-field attributes only; nothing is sent from the page. |

## Troubleshooting

- **Google warns that the app is unverified or refuses the sign-in.** Google's verification of the app is pending. See the note in [step 2](#2-sign-in-with-google-or-microsoft).
- **Red ! on the icon.** A sign-in expired. Click the notification or open Options and sign in again.
- **Companion shown as not reachable.** Compare the port in Options with `port` in `%USERPROFILE%\.code-autofill\config.json`. If the config was recreated, the token changed — run `npm run setup -- tokens` again.
- **Field not detected.** The code still shows in the popup; click to copy. If a common site isn't detected, please open an issue with the field's HTML (no codes).
- **Wrong button pressed after fill.** Turn off auto-submit in Options and report the site.
- **After updating the repo** click the reload icon on the extension card in `chrome://extensions`.
- **Other Chromium browsers** (Edge, Brave) use the same MV3 APIs and may work, but are not tested. Sign-in through `chrome.identity` may behave differently there.

---

Next: [Android](setup-android.md) · [Gmail](setup-gmail.md) · [Outlook](setup-outlook.md) · [How it works](how-it-works.md)
