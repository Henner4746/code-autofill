# Set up the Chrome extension

> [!TIP]
> **Kurzfassung (DE):** `chrome://extensions` öffnen, **Entwicklermodus** einschalten, **Entpackte Erweiterung laden** wählen und den Ordner `extension/` auswählen. Die Einstellungsseite öffnet sich automatisch: dort das Erweiterungs-Token aus `npm run setup -- tokens` einfügen und speichern. Kein Badge am Symbol = verbunden, graues **×** = Code-Dienst nicht erreichbar, rotes **!** = Token fehlt.

**Time:** 2 minutes · **You need:** Chrome 116 or newer, the companion running on the same PC (`npm start`)

> [!NOTE]
> **Planned for 1.1:** sign in with Google or Microsoft directly in the extension, so mail codes reach Chrome without the companion. This is not available yet; today the extension always connects to the companion.

## 1. Load the extension

1. Open `chrome://extensions`.
2. Turn on **Developer mode** (top right).
3. Click **Load unpacked** and select the repository's **`extension/`** folder.
4. Pin **Code Autofill** from the puzzle-piece menu so you can see its badge.

The options page opens automatically on first install.

> [!NOTE]
> Chrome may show a banner about developer-mode extensions on startup. That is normal for unpacked extensions.

## 2. Paste the extension token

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

In the options page (if it is closed, right-click the icon and choose **Options**):

| Setting | Default | Meaning |
|---|---|---|
| **Erweiterungs-Token** (*extension token*) | — | Paste the token from above. |
| **Port** | `47823` | Must match `port` in `config.json`. |
| **Auf passender Seite automatisch einfügen und absenden** (*auto-fill and submit on the matching page*) | on | Off = a matching, trusted code is still **filled** automatically, but you press the button yourself. |

Click **Speichern** (*save*). Within a few seconds the status line should read `Verbunden mit dem Code-Dienst (Port 47823)` (*connected*).

> [!IMPORTANT]
> The extension token is accepted **only from this PC** (loopback) and only from a `chrome-extension://` origin. A website can't use it, and neither can another device on your network. The phone has its own, separate token.

## 3. Check the badge

| Badge | Meaning | What to do |
|---|---|---|
| *(none)* | Connected to the companion. | — |
| grey **×** | Not connected: companion not running, wrong port, or wrong token. | Start `npm start`; check port and token. |
| red **!** | No token saved. | Paste the token in Options. |

The status dot in the popup is **green** when connected and **grey** when not.

## What you'll see

**Popup.** Click the icon to see recent codes (newest first) with service, source (SMS / Gmail / Outlook) and age. Click a code to copy it (*Kopieren*). Used codes are dimmed. Codes expire after 10 minutes.

**Automatic fill.** When a page has a code field and a fresh code (< 5 min) arrives that is trusted for *this* site, the extension fills it and — if enabled — submits. A short confirmation appears under the field: `Code von Microsoft eingefügt und bestätigt` (*code from Microsoft filled and confirmed*).

**Suggestion bar.** Otherwise, a dark strip appears below the focused field, styled like a phone keyboard's suggestion row. Up to four codes, one click to fill:

| Chip | Meaning |
|---|---|
| **blue** | The code's service matches this site. |
| **dark grey** | Origin unknown (e.g. SMS from a number, mail from a freemailer). |
| **orange, masked** `••••13`, labelled *Achtung* | The code belongs to a **different** service than this site. First click reveals it, second click fills it. This is a phishing guard: a fake login page can't get your Microsoft code with one careless click. |

Press **×** to hide the bar for 60 seconds.

**Notifications.** Each new code also triggers a silent Chrome notification with the code in the title — handy when no code field is open. If you share your screen often, turn these off under **Windows Settings > System > Notifications > Google Chrome** or in `chrome://settings/content/notifications`.

## What the extension can detect

- Inputs with `autocomplete="one-time-code"`, and inputs whose name, id, label, placeholder or `aria-label` suggest a code (many languages), with filters for ZIP, coupon, card, phone and similar fields.
- **Split code boxes** (4–8 single-character inputs) — filled via a paste event first, then digit by digit.
- Fields in **open shadow DOM** and in iframes.
- React, Angular and Vue forms: values are set through the native setter with real `input`/`change` events.

Matching always uses the **top-level page** of the tab. A Microsoft login embedded in an iframe on some other site does **not** count as Microsoft.

## Permissions explained

| Permission | Why |
|---|---|
| `storage` | Token, port and the auto-submit toggle. |
| `tabs` | Read the top-level URL of a tab to decide whether a code matches. |
| `alarms` | Reconnect if Chrome suspends the service worker. |
| `notifications` | The "new code" notification. |
| `http://127.0.0.1/*`, `http://localhost/*` | Talk to the companion. No other host. |
| Content script on all `http(s)` pages | Detect code fields. It reads form-field attributes only; codes come from the companion, nothing is sent from the page. |

## Troubleshooting

- **Grey × although the companion is running.** Compare the port in Options with `port` in `%USERPROFILE%\.code-autofill\config.json`. If the config was recreated, the token changed — run `npm run setup -- tokens` again.
- **Field not detected.** The code still shows in the popup; click to copy. If a common site isn't detected, please open an issue with the field's HTML (no codes).
- **Wrong button pressed after fill.** Turn off auto-submit in Options and report the site.
- **After updating the repo** click the reload icon on the extension card in `chrome://extensions`.
- **Other Chromium browsers** (Edge, Brave) use the same MV3 APIs and may work, but are not tested.

---

Next: [Android](setup-android.md) · [How it works](how-it-works.md)
