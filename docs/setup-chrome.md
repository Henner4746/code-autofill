# Set up the Chrome extension

> [!TIP]
> **Kurzfassung (DE):** `chrome://extensions` öffnen, **Entwicklermodus** einschalten, **Entpackte Erweiterung laden** wählen und den Ordner `extension/` auswählen. Die Einstellungsseite öffnet sich automatisch (auf Deutsch, wenn der Browser Deutsch spricht): dort unter **Konten** mit Google oder Microsoft anmelden. Die Erweiterung liest dann selbst neue Mails, sobald eine Seite ein Code-Feld zeigt. Bis Google die App überprüft hat, warnt Google bei der Anmeldung, dass die App nicht überprüft ist. Lehnt Google die Anmeldung ab: unter **Erweitert** eine eigene Google-Client-ID eintragen oder Gmail über den Companion lesen. Der Companion auf dem PC ist optional und nur für SMS-Codes vom Handy nötig (oder für Gmail per App-Passwort und Outlook mit eigener App-Registrierung): unter **Erweitert** den Erweiterungs-Token aus `codehop-companion setup tokens` eintragen. Brave und Microsoft Edge sind getestet und funktionieren wie Chrome (Abschnitt [Brave and Microsoft Edge](#brave-and-microsoft-edge)).

**Time:** 2 minutes · **You need:** Chrome 116 or newer (or [Brave or Microsoft Edge](#brave-and-microsoft-edge)), and a Google account or a personal Microsoft account. The companion on the same PC is optional.

The extension's pages follow the browser language: English by default, German when the browser is set to German. This guide uses the English labels.

## How the extension gets codes

| Path | What happens |
|---|---|
| **Direct sign-in** | After you sign in under **Accounts**, the extension reads Gmail and Outlook.com itself, read-only. It checks only while a page shows a code field: every 3 seconds for up to 3 minutes, including mail from the last 5 minutes. |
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

The folder already contains the compiled WebAssembly module (`wasm/`) with the extension's decision rules, so loading it needs no build step and no Rust toolchain.

The extension has a fixed ID (`ejmfiboikpnhbgfejgecdomlmmckoemb`), set by the public key in its manifest. Sign-in depends on it, so it stays the same however the extension is installed.

## 2. Sign in with Google or Microsoft

In the options page (if it is closed, right-click the icon and choose **Options**), under **Accounts**:

| Account | Button | Access requested |
|---|---|---|
| **Gmail** | **Sign in with Google** | `gmail.readonly`, plus your email address |
| **Outlook.com / Hotmail** | **Sign in with Microsoft** | `Mail.Read` and `offline_access`, plus your email address. Personal Microsoft accounts only. |

Sign-in runs in a browser window through `chrome.identity.launchWebAuthFlow`. Google uses the implicit flow: the access token lasts about an hour and is renewed silently while Chrome is signed in to Google. Microsoft uses the authorization code flow with PKCE: its refresh token lasts 24 hours and the extension renews it silently while Chrome is signed in to Microsoft. Access tokens are kept in `chrome.storage.session` (memory only); the account and the Microsoft refresh token are kept in `chrome.storage.local`. When a sign-in can no longer be renewed, the icon shows a red **!** and a notification asks you to sign in again.

> [!IMPORTANT]
> **Google verification is pending.** From version 1.2.0, the extension uses the project's own public OAuth clients for Google and Microsoft. Read access to Gmail is a restricted scope, and Google has not yet verified the app. Until it has, Google warns that the app is unverified (select **Advanced** and then **Go to …** to continue) and limits how many accounts can sign in. If Google refuses the sign-in, enter your own Google client ID under **Advanced > Custom OAuth client IDs** (the page shows the exact redirect URI to register, with a **Copy** button; see [Use your own OAuth client IDs](own-oauth-client.md)), or read Gmail through the [companion](#3-optional-connect-the-companion). A client ID entered there takes precedence over the built-in one.

## 3. Optional: connect the companion

Skip this step if you only use direct sign-in. You need the companion for SMS codes from your Android phone, or if you prefer Gmail with an app password and Outlook with your own app registration ([Gmail](setup-gmail.md), [Outlook](setup-outlook.md)).

The extension authenticates to the companion with its own token. Print it with:

```powershell
codehop-companion setup tokens
```

```text
=== Chrome extension ===
Extension token (enter it in the extension settings):
  <EXTENSION_TOKEN>
Port: 47823
```

In the options page, open **Advanced > Code service on the PC**:

| Setting | Default | Meaning |
|---|---|---|
| **Extension token** | — | Paste the token from above. |
| **Port** | `47823` | Must match `port` in `config.json`. |

Click **Save**. Within a few seconds the status line should report that the code service on the PC is connected.

While the companion is connected, the extension and the companion share the *used* state of its codes: a code you fill in or copy in the browser is reported with `POST /api/codes/{id}/used`, so the phone and other clients grey it out too, and a code used elsewhere is greyed out in the popup and its notification disappears (see the [API reference](api.md#post-apicodesidused)). Codes the extension reads from mail itself are not sent to the companion.

> [!IMPORTANT]
> The extension token is accepted **only from this PC** (loopback) and only from a `chrome-extension://` origin. A website can't use it, and neither can another device on your network. The phone has its own, separate token.

## 4. Behavior settings

| Setting | Default | Meaning |
|---|---|---|
| **Fill in and submit automatically on the matching page** | on | Off = a matching, trusted code is still **filled** automatically, but you press the button yourself. |
| **Sites without automatic submit** | empty | Sites (registrable domains such as `contoso.com`) where a matching code is filled in but never submitted. A site is added with **Don't auto-submit on this site** in the confirmation after an automatic submit (or in the popup shortly after); each entry has a **Remove** button. The list is a setting in `chrome.storage.local`; it holds no codes. |

## What you'll see

**Popup.** Click the icon to see recent codes, newest first. Each code is a button showing the digits in groups (`482 913`), the service, the source (SMS / Gmail / Outlook), its age and the time left (*expires in 7 min*); codes expire after 10 minutes. Click a code to copy it. Below a code that belongs to the site in the active tab, **Fill on this page** fills it into that page's code field (the same path as a click in the suggestion bar, without submitting). For any other site the button is disabled. On a web page, codes of a **different** service stay masked (`••••13`): the first click shows the code, the second copies it. Used codes are greyed out and crossed through. The status dot is **green** when at least one source is available (a signed-in account or the companion).

**Automatic fill.** When a page has a code field and a fresh code (< 5 min) arrives that is trusted for *this* site, the extension fills it and — if enabled — submits. A short confirmation appears under the field: `Code from Microsoft filled in and submitted`, with a **Don't auto-submit on this site** button (see [behavior settings](#4-behavior-settings)). Bank, payment and TAN codes are never filled in, submitted or copied without a click.

**Suggestion bar.** Otherwise, a dark strip appears below the focused field, styled like a phone keyboard's suggestion row. Up to four codes, one click to fill:

| Chip | Meaning |
|---|---|
| **blue** | The code's service matches this site. |
| **dark grey** | Origin unknown (e.g. SMS from a number, mail from a freemailer). |
| **orange, masked** `••••13`, labelled *Caution* | The code belongs to a **different** service than this site. First click reveals it, second click fills it. This is a phishing guard: a fake login page can't get your Microsoft code with one careless click. |

Press **×** or **Escape** to hide the bar for 60 seconds.

**Keyboard and screen readers.** The bar is a toolbar named *Codehop: one-time codes*. In the code field, **Alt+Down arrow** moves into the bar (and opens it again after Escape); **Left/Right arrow**, **Home** and **End** move between codes, **Enter** or **Space** fills, **Escape** closes the bar and returns to the field. A masked code is read as *Hidden code ending in 13*; after the first press it is marked as pressed and the confirmation is announced. Confirmations under the field are announced through a polite live region.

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
| `'wasm-unsafe-eval'` in the extension pages' content security policy | Not a permission, but listed in the manifest: Chrome needs it to run the extension's own WebAssembly module (`wasm/codehop_wasm_bg.wasm`), which makes the code, sender and origin decisions. It allows no `eval` of JavaScript and loads no code from outside the extension. |

## Troubleshooting

- **Google warns that the app is unverified or refuses the sign-in.** Google's verification of the app is pending. See the note in [step 2](#2-sign-in-with-google-or-microsoft).
- **Red ! on the icon.** A sign-in expired. Click the notification or open Options and sign in again.
- **Companion shown as not reachable.** Compare the port in Options with `port` in `%USERPROFILE%\.code-autofill\config.json`. If the config was recreated, the token changed — run `codehop-companion setup tokens` again. `codehop-companion doctor` checks whether the companion is running and on which port.
- **Field not detected.** The code still shows in the popup; click to copy. If a common site isn't detected, please open an issue with the field's HTML (no codes).
- **Wrong button pressed after fill.** Turn off auto-submit in Options and report the site.
- **After updating the repo** click the reload icon on the extension card in `chrome://extensions`.
- **Brave or Microsoft Edge.** See [Brave and Microsoft Edge](#brave-and-microsoft-edge).

## Brave and Microsoft Edge

Codehop runs in Brave and Microsoft Edge as it does in Chrome. Load it the same way: open `brave://extensions` or `edge://extensions`, turn on **Developer mode**, choose **Load unpacked** and select the folder. The extension ID, and with it the sign-in redirect URI `https://ejmfiboikpnhbgfejgecdomlmmckoemb.chromiumapp.org/`, is the same in all three browsers. The options page shows it under **Advanced > Custom OAuth client IDs**, with a **Copy** button, and shows a short hint when it detects Brave or Edge.

**Tested** on 4 December 2026 on Windows 11 with Brave 1.100.62 (Chromium 158.0.8127.108) and Microsoft Edge 158.0.4370.45, each with a fresh temporary profile, plus Chromium 156 for comparison. The same automated run passed in all three (46 of 46 checks each):

| Area | Result in Brave and Edge |
|---|---|
| Service worker, extension ID | Starts; ID `ejmfiboikpnhbgfejgecdomlmmckoemb` as in Chrome. |
| Options page | Renders; redirect URI and **Copy** work; the Brave or Edge hint appears only in that browser. |
| Companion | WebSocket to `127.0.0.1` connects; used-state sync works both ways. |
| Code fields | Auto-fill and auto-submit on the matching site, suggestion bar on other sites, six split boxes, keyboard access, **Don't auto-submit on this site**. |
| Popup | Renders with grouped digits, countdown, masking and **Fill on this page**. |
| Sign-in windows | Google opens its normal sign-in page, Microsoft its sign-in page; a silent renewal attempt reaches both providers and comes back to the extension. |

Not covered by the test: completing a sign-in with a real Google or Microsoft account (an automated test enters no credentials), and the Chrome Web Store install path.

Known differences:

- **Brave: "Allow Google login for extensions".** Brave has this switch under `brave://settings/extensions`; it is off in a new profile. In the test, the Google sign-in window opened and the silent renewal reached Google with the switch off. If Google sign-in fails in your Brave anyway, turn the switch on and try again. If Google still refuses, use [your own Google client ID](own-oauth-client.md) with the redirect URI from the options page.
- **Brave Shields** did not get in the way in the test (Shields at their defaults): code fields were detected, and the sign-in windows and the connection to the companion on `127.0.0.1` worked. If a site's code field is not detected with Shields up, report it like any other site.
- **Edge and your Windows account.** Edge can sign you in to Microsoft sites with the account you use in Windows. The Microsoft sign-in window may therefore show **Choose an account** with that account already listed: pick the one whose Outlook.com mailbox Codehop should read.
- **Notifications** appear as Brave or Edge notifications in Windows; turn them off for that browser under **Windows Settings > System > Notifications**.

---

Next: [Android](setup-android.md) · [Gmail](setup-gmail.md) · [Outlook](setup-outlook.md) · [How it works](how-it-works.md)
