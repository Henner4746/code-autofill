# How it works

> [!TIP]
> **Kurzfassung (DE):** Alle Quellen (SMS, Gmail, Outlook) laufen durch dieselbe Pipeline, egal ob App und Erweiterung die Mails nach der Anmeldung selbst lesen oder der optionale Companion auf dem PC: Code finden, Dienst bestimmen, Vertrauen prüfen, 10 Minuten im Arbeitsspeicher halten, an Chrome und Handy ausliefern. Automatisch eingefügt und abgeschickt wird **nur**, wenn der Dienst des Codes zur Domain der Hauptseite im Tab passt, eine Mail per DMARC/DKIM echt ist, sie nicht im Spam lag und es kein Bank-/TAN-Code ist. Alles andere landet als Vorschlag in der Leiste; Codes eines **anderen** Dienstes werden maskiert und brauchen zwei Klicks.

## Architecture

```mermaid
flowchart LR
  Mail[(Gmail API<br/>Microsoft Graph)]
  subgraph Phone[Android phone]
    SMS[SMS inbox] --> App[Codehop app]
    App -->|clipboard / autofill| KB[Keyboard suggestion strip]
  end
  subgraph PC[Windows PC]
    direction TB
    Ext[Chrome extension]
    C[Companion, optional<br/>Node.js · port 47823]
    Gmail[(Gmail<br/>IMAP IDLE)] --> C
    Outlook[(Outlook.com<br/>Graph polling)] --> C
    C <-->|WebSocket, loopback only| Ext
  end
  Mail -->|direct sign-in, read-only| App
  Mail -->|direct sign-in, read-only| Ext
  App -.->|POST /api/sms| C
  C -.->|GET /api/wait long-poll| App
  Ext -.->|nudge: code field open| C
```

There is no Codehop server. Each component works on its own:

- **Android app.** Recognizes codes in incoming SMS on the phone. After you sign in with Google or Microsoft, it reads Gmail (Gmail API, `gmail.readonly`) and Outlook.com (Microsoft Graph, `Mail.Read`) directly: every 3 seconds for 2 minutes when a code is expected (a code field asks for autofill, the app, its notification or its Quick Settings tile is opened), every 20 seconds while the screen is on, and not at all while the screen is off. It applies the same sender verification (`MailAuth.kt`, a port of `mailauth.js`) and the same spam, finance and TAN rules as the companion; the service table is copied from `companion/src/services.json` at build time.
- **Chrome extension.** After you sign in, it reads Gmail and Outlook.com directly while a page shows a code field: every 3 seconds for up to 3 minutes. It runs the same extraction, origin and trust rules as the companion (`extension/lib/extract.js`, `extension/lib/mailauth.js` and `extension/lib/services.json` are generated from the companion's sources).
- **Companion (optional, dashed lines).** Runs on your own PC. It receives SMS forwarded by the phone and pushes the codes to Chrome, reads Gmail over IMAP and Outlook.com over Graph with your own credentials, and serves the extension and the phone with per-client tokens.

Direct sign-in uses public OAuth clients registered by the maintainer (from version 1.2.0). Gmail read access is a restricted scope; until Google has verified the app, Google shows an unverified-app warning and limits the number of accounts. Users can enter their own client ID under *Advanced* or read Gmail through the companion.

The pipeline below is described for the companion (`companion/src/`). The extension's `lib/pipeline.js` and `lib/mail.js` implement the same steps for mail it reads itself.

## The pipeline

Every message, whatever its source, goes through `companion/src/ingest.js`:

| Step | What happens | Code |
|---|---|---|
| **1. Receive** | SMS via `POST /api/sms`; Gmail via IMAP IDLE on *All Mail* + *Spam*; Outlook via Graph on *Inbox* + *Junk Email*. | `server.js`, `sources/` |
| **2. Extract** | Find the code in subject + body. | `extract.js` |
| **3. Resolve origin** | Map the sender to a service and its login domains. | `services.js` |
| **4. Verify** | Mail: DMARC/DKIM of the `From:` domain. Mail from the spam folder is untrusted. | `mailauth.js` |
| **5. Classify** | Decide `autoSubmit`: trusted, not a finance service, no payment/TAN wording. | `ingest.js` |
| **6. Store** | In RAM only, 10-minute lifetime, de-duplicated. | `store.js` |
| **7. Deliver** | WebSocket push to the extension; long-poll answer to the phone. | `server.js` |
| **8. Decide on the page** | The extension compares the code's domains with the tab's top-level host. | `extension/content.js` |

**Nudge.** When the extension detects a code field, it tells the companion. Gmail immediately sends an IMAP `NOOP` to flush new mail; Outlook switches from 20-second to 3-second polling for 2 minutes. Nudges are de-duplicated within 2 seconds.

## Code extraction

`extract.js` works without any per-service templates.

### 1. WebOTP format (exact)

If the **last line** of the message is in the [WebOTP / origin-bound](https://wicg.github.io/sms-one-time-codes/) format, it wins outright:

```text
Your Example code is 482913.

@example.com #482913
```

Confidence `1.0`, and `example.com` becomes the code's origin domain.

### 2. Candidates

| Kind | Example | Notes |
|---|---|---|
| `prefixed` | `G-482913` | Only the digits are filled. Highest priority. |
| `split` | `482 913`, `482-913` | Joined to `482913` (max 8 digits). |
| `digits` | `482913` | 4–8 digits. |
| `alnum` | `X7K2QF` | 5–10 uppercase letters + digits, at least one of each. Needs strong context. |

Overlapping candidates keep the more specific kind. The patterns refuse digits that are part of amounts (`€`, `EUR`, `USD`, `$`, `%`), times (`Uhr`, `h`, `min`), decimals and dates (`12.05.`), or follow `+`, `#`, `€`, `$`.

### 3. Scoring

| Signal | Score |
|---|---|
| Length 6 / length 4, 5, 7, 8 / other | +3 / +1.5 / +0.5 |
| Prefixed (`G-…`) | +3 |
| Alphanumeric | −1.5 |
| Looks like a year (current year ±1, or next to a month name/©) | −3 |
| All same digit (`000000`) | −2 |
| Alone on its own line | +3 |
| Distance to a keyword (`code`, `Bestätigungscode`, `verification`, `TAN`, `código`, `код`, … 51 terms in German, English and about 10 other languages): ≤5 / ≤25 / ≤80 / ≤200 chars, or further | +6 / +4.5 / +3 / +1 / −1 |
| Keyword *after* the code (`482913 is your code`) | distance × 1.5 |
| Within 30 chars after `order`, `invoice`, `customer`, `tracking`, `IBAN`, `amount`, `phone`, `ticket`, `reference`, … (EN/DE) | −5 |
| Preceded by `+` (phone number) | −5 |

### 4. Acceptance

- **With a keyword:** best score ≥ 5 (alphanumeric ≥ 6). Confidence = score / 12, capped at 1; ×0.6 if the runner-up is within one point.
- **Without any keyword:** only if the message is ≤ 220 characters and contains **exactly one** numeric candidate scoring ≥ 3. Confidence 0.5.
- Otherwise: no code. A missed code is better than a wrong one.

## Origin and matching

`services.js` turns the sender into a **service** and a list of **login domains** — see [the service table](services.md) for all 78 built-in services and the lookup order.

| Source | Origin from | Example input | Result |
|---|---|---|---|
| WebOTP line | the `@domain` | `@github.com` | GitHub, `github.com` |
| SMS | sender name, then service keyword in text | `Microsoft` | Microsoft, `live.com`, `microsoftonline.com`, … |
| Mail, known service | `From:` domain | `accountprotection.microsoft.com` | Microsoft |
| Mail, unknown sender | the `From:` domain itself | `security@bank.example` | `bank.example` |
| Mail from a freemailer / bulk sender | none | `someone@gmail.com` | no domains |

**Page match.** In Chrome, a code matches when the **top-level host of the tab** equals one of its domains or is a subdomain (`login.live.com` matches `live.com`; `live.com.evil.example` does not). The extension's service worker supplies the top-level host to every frame, so an iframe can't claim to be the page.

## Mail sender verification

Display names and `From:` lines are trivial to forge. `mailauth.js` therefore reads only the **topmost** `Authentication-Results` header — the one your own provider (Gmail or Outlook) added. Lower headers can be injected by the sender and are ignored.

A mail counts as verified if that header shows, for the registrable domain of the `From:` address:

- `dmarc=pass … header.from=<domain>`, or
- `dkim=pass … header.d=<domain>` (or `header.i=@…<domain>`), or
- Microsoft's `compauth=pass` together with `dmarc=pass`/`bestguesspass` mentioning the domain.

**One exception:** Outlook.com delivers Microsoft's own security mails internally, often without any `Authentication-Results` header. A mail fetched from Outlook with **no** such header at all, whose sender resolves to the Microsoft service, is treated as verified. External mail always gets the header, so a forgery can't use this path.

## Auto-submit decision table

The companion sets one flag per code, `autoSubmit`:

```text
trusted     = has login domains
              AND (source is SMS
                   OR (not in spam AND sender verified))
autoSubmit  = trusted AND service is not finance AND text has no payment/TAN wording
```

The extension then decides per page:

| Source | Sender verified | Service | Page matches code? | Result |
|---|---|---|:---:|---|
| SMS / WebOTP | Not applicable (sender name) | known, regular | Yes | **Auto-fill + submit** |
| Mail (inbox) | Yes (DMARC/DKIM) | known, regular | Yes | **Auto-fill + submit** |
| Mail (inbox) | Yes (DMARC/DKIM) | unknown sender domain | Yes (that domain) | **Auto-fill + submit** |
| any | any | **finance** (bank, payment, crypto) | Yes | Suggest, highlighted |
| any | any | any, text mentions TAN / payment / transfer | Yes | Suggest, highlighted |
| Mail | No | any | Yes | Suggest, highlighted |
| Mail (**spam**) | any | any | Yes | Suggest, highlighted |
| SMS from a number, no keyword / mail from freemailer | Not applicable | **unknown** (no domains) | Not applicable | Suggest, plain |
| any | any | known | No (**different site**) | **Warn**: masked, two clicks |

Additional rules on the page:

- **Freshness.** Only codes younger than **5 minutes** are auto-filled. Older ones (up to 10 minutes) are suggested.
- **Already filled.** A field that already holds 4+ characters is left alone.
- **Extension option off.** With *auto-submit* turned off in the extension, the *Auto-fill + submit* rows still fill the field but don't press the button. The same applies per site: after an automatic submit, **Don't auto-submit on this site** adds the tab's site to a list (kept in the extension's local storage and editable in the options).
- **Submit heuristic.** After filling, the extension waits 700 ms. If the page navigated or the field disappeared (many sites submit on the last digit), it does nothing. Otherwise it clicks the Microsoft sign-in button if present, else the form's submit button, else a button labelled *Verify / Continue / Weiter / Bestätigen / …* — never one labelled *Resend / Back / Cancel / Help*. Last resort: `form.requestSubmit()` or Enter.
- **No code field detected,** but a code under 3 minutes old exists: focusing an empty text-like input shows the suggestion bar anyway.

### On the phone

The phone gets codes from SMS it receives, from mail it reads after sign-in, and, when paired, from the companion via `/api/wait`. There is no page to match against, so the origin check above applies to Chrome only; you are choosing where to paste. The trust rules still apply:

| Code | On the phone |
|---|---|
| Trusted (SMS with a known or unknown sender, or mail with DMARC/DKIM pass), not finance, no TAN or payment wording | Copied to the clipboard as a sensitive clip, offered in the keyboard strip and the optional autofill service, shown as a heads-up notification and on the Quick Settings tile. |
| Spam, unverified mail sender, finance service, or TAN / payment / transfer wording | Shown silently with a label on the *Codes to check* notification channel and in the app. Never copied automatically, never offered above the keyboard or on the tile. |

Copied codes are cleared from the clipboard when they expire. Notifications hide the digits on the lock screen.

### Used state across devices

When a code is filled in Chrome or copied on the phone, the client reports it to the companion with `POST /api/codes/{id}/used`. The companion broadcasts `{"type":"used","id":…}` over WebSocket and long-poll, and every client greys the code out; the phone also removes its notification and clears it from the clipboard. Only the code's id travels; codes that the app or the extension read from mail themselves stay on that device. See the [API reference](api.md#post-apicodesidused).

## Security model

| Threat | Mitigation |
|---|---|
| Phishing page asks for your Microsoft code | Code is only auto-filled on Microsoft's own domains. Elsewhere it's masked and needs two deliberate clicks. |
| Fake mail claiming to be from a service | Only the topmost `Authentication-Results` counts; DMARC/DKIM must pass for the exact `From:` domain. |
| Spoofed SMS sender name | SMS can't be authenticated. A sender name only maps to a fixed list of that service's own domains, so a spoofed SMS can at most fill a code on the *real* service's site. |
| Code from a spam mail | Suggest only. |
| Bank / TAN code auto-approving a payment | Finance services and payment/TAN wording are never auto-submitted. |
| A website talks to the companion | The extension token works only from loopback **and** a `chrome-extension://` origin. Websites can't read `chrome.storage` of the extension. |
| Another device on the LAN | Needs the phone token. Tokens are compared in constant time. |
| Forged SMS POSTs from a third-party forwarder | Optional HMAC signature (`X-Signature`) via `smsHmacSecret`. |
| Flooding the companion with SMS | `POST /api/sms` needs the phone token, accepts at most 4 KB and 30 requests per minute per token. The SMS text is discarded right after extraction; a stored code keeps only the code, sender, service and a finance flag. |
| A pairing link from a web page or another app redirects SMS codes | The app shows the target and asks for confirmation, and accepts only loopback, private LAN and Tailscale hosts with a token of at least 16 characters. `npm run setup -- phone` offers only addresses the app accepts. |
| Codes leaking to disk | Codes live in RAM for 10 minutes and are never written; the extension keeps recent codes only in `chrome.storage.session` (memory). Logs show at most the first two characters of a code followed by a fixed mask, and never a subject, SMS or mail body. |
| Codes visible on the phone | Notifications hide the digits on the lock screen. Copied codes are marked as sensitive, so Android hides them in clipboard previews, and are cleared from the clipboard when they expire. |
| Stolen sign-in tokens on the phone | Tokens are encrypted with AES-256-GCM under a key held in the Android Keystore; the key never leaves the device. Mail scopes are read-only. |
| Stolen sign-in tokens in Chrome | Access tokens live in `chrome.storage.session` (memory). The Microsoft refresh token and the account are kept in `chrome.storage.local` in your Chrome profile; scopes are read-only. |
| Stolen config | Gmail app password and Microsoft tokens are encrypted with Windows DPAPI (current user). `config.json` holds the client tokens in plain text — keep your Windows account protected. |

**Not covered:** malware running as your Windows user can read DPAPI secrets, the Chrome profile and talk to the companion like the extension. Plain-HTTP traffic on your LAN is not encrypted (use Tailscale outside trusted networks).

## Configuration reference

This section covers the companion. The app and the extension keep their settings on the device and are configured in their own settings screens.

`%USERPROFILE%\.code-autofill\config.json` (override the folder with the `CODE_AUTOFILL_HOME` environment variable). Created on first start; missing tokens are generated automatically (24 random bytes, base64url).

```json
{
  "port": 47823,
  "host": "0.0.0.0",
  "tokens": { "extension": "<EXTENSION_TOKEN>", "phone": "<PHONE_TOKEN>" },
  "gmail": { "enabled": true, "user": "you@gmail.com" },
  "outlook": { "enabled": true, "clientId": "00000000-0000-0000-0000-000000000000", "pollSeconds": 20 },
  "burst": { "seconds": 120, "intervalSeconds": 3 },
  "smsHmacSecret": "<optional-shared-secret>"
}
```

| Key | Default | Meaning |
|---|---|---|
| `port` | `47823` | HTTP + WebSocket port. Change it in the extension options too. |
| `host` | `0.0.0.0` | `127.0.0.1` = this PC only (no phone). |
| `tokens.extension` / `tokens.phone` | generated | Per-client bearer tokens. Delete one to regenerate on next start. |
| `gmail.*` | disabled | Set by `npm run setup -- gmail`. |
| `outlook.*` | disabled | Set by `npm run setup -- outlook`. |
| `burst.*` | 120 s / 3 s | Fast polling after a nudge (Outlook). |
| `smsHmacSecret` | unset | If set, every `POST /api/sms` must carry a valid `X-Signature`. See [API](api.md#hmac-signature). |

Secrets live next to it, DPAPI-encrypted: `secrets.bin` (Gmail app password), `msal-cache.bin` (Microsoft tokens). With `npm run autostart`, the log goes to `companion.log` in the same folder.
