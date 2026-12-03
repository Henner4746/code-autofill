# API reference

> [!TIP]
> **Kurzfassung (DE):** Der Companion lauscht auf Port **47823** (HTTP + WebSocket `/ws`). Jeder Aufruf außer `/health` braucht ein Token (`Authorization: Bearer …`, `X-Token` oder `?token=`). Das **Erweiterungs-Token** gilt nur vom PC selbst und nur mit `chrome-extension://`-Origin; das **Handy-Token** gilt im Netz. SMS-Weiterleitungs-Apps (eigene App, „SMS to URL Forwarder“, Tasker …) schicken an `POST /api/sms`; optional mit HMAC-Signatur im Header `X-Signature` (`smsHmacSecret` in `config.json`).

Base URL: `http://<host>:47823` — `127.0.0.1` from the PC, the LAN or Tailscale address from the phone. Port and bind address come from `config.json` (`port`, `host`).

All HTTP responses are JSON (`application/json; charset=utf-8`) with `Cache-Control: no-store`. Request bodies are limited to **64 KB**.

## Authentication

Every endpoint except `GET /health` needs a token. The companion accepts it in this order:

1. `Authorization: Bearer <token>`
2. `X-Token: <token>`
3. Query parameter `?token=<token>`

Prefer the header — query strings tend to end up in logs. Tokens are compared in constant time.

| Token | Client | Accepted from | Restrictions |
|---|---|---|---|
| `tokens.extension` | Chrome extension | **Loopback only** (`127.0.0.1`, `::1`) | If an `Origin` header is present, it must start with `chrome-extension://`. Can't post SMS. |
| `tokens.phone` | Android app, SMS forwarders | Anywhere the port is reachable | Can't read `/api/status`. |

Both tokens live in `%USERPROFILE%\.code-autofill\config.json`. Print them with `npm run setup -- tokens` (extension) and `npm run setup -- phone` (phone).

## Endpoints

| Method | Path | Client | Purpose |
|---|---|---|---|
| `GET` | [`/health`](#get-health) | anyone | Liveness check |
| `POST` | [`/api/sms`](#post-apisms) (alias `/sms`) | phone | Submit an SMS |
| `GET` | [`/api/codes`](#get-apicodes) | both | Current codes |
| `GET` | [`/api/wait`](#get-apiwait) | both | Long-poll for new codes |
| `POST` | [`/api/nudge`](#post-apinudge) | both | "A code field is open" |
| `POST` | [`/api/used`](#post-apiused) | both | Mark a code as used |
| `GET` | [`/api/status`](#get-apistatus) | extension | Source status |
| `GET` | [`/ws`](#websocket-ws) | both | WebSocket push channel |

### Code object

Every code returned by the API has this shape:

```json
{
  "id": "6f1c2a7e-3b0d-4d5e-9a51-2c8f7b4e1d90",
  "code": "482913",
  "source": "outlook",
  "from": "Microsoft account team <account-security-noreply@accountprotection.microsoft.com>",
  "serviceId": "microsoft",
  "serviceName": "Microsoft",
  "domains": ["microsoft.com", "live.com", "microsoftonline.com", "…"],
  "autoSubmit": true,
  "confidence": 1,
  "receivedAt": 1764795600000,
  "expiresAt": 1764796200000,
  "used": false,
  "preview": "Microsoft account security code Please use the following security code for th…"
}
```

| Field | Type | Meaning |
|---|---|---|
| `id` | string (UUID) | Random per code. Use it for `/api/used`. |
| `code` | string | The code to enter. |
| `source` | `"sms"` \| `"gmail"` \| `"outlook"` | Where it came from. |
| `from` | string | SMS sender, or `Name <address>` for mail. |
| `serviceId`, `serviceName` | string \| null | Matched service from the [service table](services.md), or `null`. |
| `domains` | string[] | Login domains where the code may be filled. Empty = unknown origin. |
| `autoSubmit` | boolean | `true` = trusted for automatic fill + submit on a matching page. See the [decision table](how-it-works.md#auto-submit-decision-table). |
| `confidence` | number 0–1 | Extraction confidence (`1` for WebOTP format, `0.5` for keyword-less fallback). |
| `receivedAt`, `expiresAt` | number (ms since epoch) | `expiresAt` = `receivedAt` + 10 min. |
| `used` | boolean | Set once any client marks it used. |
| `preview` | string | First 80 characters of subject (mail) or text (SMS), whitespace collapsed. |

### Errors

| Status | Body | When |
|---|---|---|
| `400` | `{"error":"text fehlt"}` | `/api/sms` without message text (*text missing*). |
| `401` | `{"error":"unauthorized"}` | Missing/wrong token, or extension token from a non-loopback address / foreign origin. |
| `401` | `{"error":"Signatur ungültig"}` | HMAC signature missing or wrong (*signature invalid*). |
| `403` | `{"error":"nur Handy"}` | Extension token on `/api/sms` (*phone only*). |
| `403` | `{"error":"nur Erweiterung"}` | Phone token on `/api/status` (*extension only*). |
| `404` | `{"error":"not found"}` | Unknown path or method. |
| `500` | `{"error":"internal"}` | Unexpected error. Bodies over 64 KB are rejected and the connection is closed. |

---

### `GET /health`

No authentication.

```json
{ "ok": true }
```

### `POST /api/sms`

Submit one SMS. Phone token only. Alias: `POST /sms`.

The body may be **JSON** or **`application/x-www-form-urlencoded`**. Field names are normalized so most SMS forwarders work without a custom template:

| Meaning | Accepted field names (first non-empty wins) |
|---|---|
| Sender | `from`, `sender`, `phoneNumber`, `address`, `number`, `originatingAddress` |
| Text **(required)** | `text`, `message`, `body`, `msg`, `content` |
| Received time | `receivedAt`, `timestamp`, `sentStamp`, `receivedStamp`, `date` — epoch **ms** or **seconds** (values < 10¹² are treated as seconds), or any `Date.parse`-able string. Default: now. |
| De-duplication ID | `id` (optional) — the same `id` is ingested only once. Without it, duplicates are detected by sender + code. |

```bash
curl -X POST http://192.168.1.20:47823/api/sms \
  -H "Authorization: Bearer <PHONE_TOKEN>" \
  -H "Content-Type: application/json" \
  -d '{"from":"Microsoft","text":"Use 482913 as Microsoft account security code","receivedAt":1764795600000}'
```

Response — `code` is `null` when the text contains no code, or when it is a duplicate or older than 10 minutes:

```json
{ "ok": true, "code": { "id": "…", "code": "482913", "source": "sms", "serviceId": "microsoft", "autoSubmit": true, "…": "…" } }
```

#### Third-party SMS forwarders

You don't need the Code Autofill Android app to feed SMS codes. Any app that can POST an SMS to a URL works.

**[SMS to URL Forwarder](https://github.com/bogkonstantin/android_income_sms_gateway_webhook)** (open source, F-Droid / Play)

| Setting | Value |
|---|---|
| Webhook URL | `http://<PC-IP>:47823/api/sms` |
| Headers | `{"Authorization": "Bearer <PHONE_TOKEN>"}` (or append `?token=<PHONE_TOKEN>` to the URL) |
| Payload template | `{"from":"%from%","text":"%text%","sentStamp":%sentStamp%,"receivedStamp":%receivedStamp%}` |
| Sender filter | optional — restrict to code senders if you like |

**Tasker**: profile *Event > Phone > Received Text*, task *Net > HTTP Request*:

| Field | Value |
|---|---|
| Method | `POST` |
| URL | `http://<PC-IP>:47823/api/sms` |
| Headers | `Authorization:Bearer <PHONE_TOKEN>` |
| Body | `{"from":"%SMSRF","text":"%SMSRB"}` |
| Content type | `application/json` |

Tasker inserts the SMS text verbatim, so a message containing `"` produces invalid JSON and is dropped. Codes rarely contain quotes, but if you see `400` responses, have Tasker escape the text first.

#### HMAC signature

To make sure only your forwarder can post SMS — even if the phone token leaks — set a shared secret in `config.json`:

```json
{ "smsHmacSecret": "<long-random-secret>" }
```

Restart the companion. From then on, every `POST /api/sms` (from **any** client, including the Code Autofill app) must carry:

```text
X-Signature: hex( HMAC-SHA256( smsHmacSecret, <raw request body bytes> ) )
```

- Computed over the **exact raw body** as sent — re-serializing JSON changes the bytes.
- Hex, case-insensitive.
- A missing or wrong signature returns `401 {"error":"Signatur ungültig"}`.
- The phone token is still required in addition.

Generate a signature for testing:

```bash
BODY='{"from":"Microsoft","text":"Use 482913 as Microsoft account security code"}'
SIG=$(printf '%s' "$BODY" | openssl dgst -sha256 -hmac '<long-random-secret>' -hex | sed 's/^.* //')
curl -X POST http://127.0.0.1:47823/api/sms \
  -H "Authorization: Bearer <PHONE_TOKEN>" -H "Content-Type: application/json" \
  -H "X-Signature: $SIG" -d "$BODY"
```

```powershell
$body = '{"from":"Microsoft","text":"Use 482913 as Microsoft account security code"}'
$hmac = [System.Security.Cryptography.HMACSHA256]::new([Text.Encoding]::UTF8.GetBytes('<long-random-secret>'))
$sig  = -join ($hmac.ComputeHash([Text.Encoding]::UTF8.GetBytes($body)) | ForEach-Object { $_.ToString('x2') })
Invoke-RestMethod -Method Post -Uri http://127.0.0.1:47823/api/sms -ContentType 'application/json' `
  -Headers @{ Authorization = 'Bearer <PHONE_TOKEN>'; 'X-Signature' = $sig } -Body ([Text.Encoding]::UTF8.GetBytes($body))
```

> [!NOTE]
> SMS to URL Forwarder and the companion both use `X-Signature` = hex HMAC-SHA256 of the body. Check your forwarder's documentation for its exact signing scheme before enabling `smsHmacSecret`; a mismatch rejects every SMS.

### `GET /api/codes`

All unexpired codes, newest first.

```json
{ "codes": [ { "id": "…", "code": "482913", "…": "…" } ] }
```

### `GET /api/wait`

Long-poll for new codes — the Android app uses this instead of a WebSocket.

| Query | Meaning |
|---|---|
| `since` | Epoch ms. Only codes with `receivedAt > since` and `used == false` are returned. Default `0`. |

- If matching codes already exist, the response is immediate.
- Otherwise the request is held open for up to **45 seconds** and answered ~50 ms after the next new code (or with an empty list on timeout).
- Use the returned `now` as the next `since`.

```json
{ "codes": [ { "id": "…", "code": "482913", "…": "…" } ], "now": 1764795612345 }
```

```bash
curl "http://192.168.1.20:47823/api/wait?since=0" -H "Authorization: Bearer <PHONE_TOKEN>"
```

### `POST /api/nudge`

Tell the companion that a code field is open, so mail sources check **now**: Gmail sends an IMAP `NOOP`; Outlook polls every 3 s for the next 2 minutes. Nudges within 2 s of each other are ignored.

```json
{ "hostname": "login.live.com" }
```

Response: `{ "ok": true }`. `hostname` is only used for the log.

### `POST /api/used`

Mark a code as used. It stays listed until it expires, but `/api/wait` no longer returns it, and every connected WebSocket client gets a `used` event.

```json
{ "id": "6f1c2a7e-3b0d-4d5e-9a51-2c8f7b4e1d90" }
```

Response: `{ "ok": true }` (also for unknown IDs).

### `GET /api/status`

Extension token only.

```json
{
  "sources": [
    { "folder": "gmail/alle", "state": "bereit (IDLE)", "error": null },
    { "folder": "gmail/spam", "state": "bereit (IDLE)", "error": null },
    { "folder": "outlook", "state": "bereit", "error": null }
  ],
  "codes": 1
}
```

`state` values are German: `startet` (*starting*), `verbindet` (*connecting*), `bereit` / `bereit (IDLE)` (*ready*), `schnell (Code-Feld offen)` (*fast polling*), `getrennt` (*disconnected, retrying*), `fehlt` (*folder not visible via IMAP*), `Fehler` (*error*). `error` carries the last error message or `null`.

## WebSocket `/ws`

```text
ws://127.0.0.1:47823/ws?token=<EXTENSION_TOKEN>
```

Same authentication as HTTP (header or `?token=`; browsers can only use the query parameter). Invalid tokens get a raw `HTTP/1.1 401 Unauthorized` and the socket is closed. Messages are JSON text frames, max **16 KB**.

**Server to client**

| `type` | Payload | When |
|---|---|---|
| `hello` | `{ "type":"hello", "client":"extension", "codes":[…] }` | Right after connecting; `client` is `"extension"` or `"phone"`. |
| `code` | `{ "type":"code", "code":{…} }` | A new code was ingested. |
| `used` | `{ "type":"used", "id":"…" }` | A client marked a code as used. |
| `pong` | `{ "type":"pong" }` | Reply to `ping`. |

**Client to server**

| `type` | Payload | Effect |
|---|---|---|
| `nudge` | `{ "type":"nudge", "hostname":"login.live.com" }` | Same as `POST /api/nudge`. |
| `used` | `{ "type":"used", "id":"…" }` | Same as `POST /api/used`. |
| `ping` | `{ "type":"ping" }` | Server answers `pong`. |

The server sends a WebSocket-level ping every **20 s** and terminates connections that didn't answer the previous one. The extension additionally sends an application `ping` every 20 s, which keeps Chrome's MV3 service worker alive (Chrome 116+).

## Minimal client example (Node.js ≥ 22)

```js
// Prints every new code. Run on the PC with the extension token,
// or anywhere with the phone token (then use the LAN address).
const token = process.env.CODE_AUTOFILL_TOKEN;
const ws = new WebSocket(`ws://127.0.0.1:47823/ws?token=${encodeURIComponent(token)}`);
ws.onmessage = (ev) => {
  const msg = JSON.parse(ev.data);
  if (msg.type === 'code') console.log(`${msg.code.serviceName ?? msg.code.from}: ${msg.code.code}`);
};
```

> [!IMPORTANT]
> Node's built-in `WebSocket` (Node 22+) sends no `Origin` header, so the extension token works from loopback. Any program running as your Windows user can do the same — the companion trusts the local machine.
