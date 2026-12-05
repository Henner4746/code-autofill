# API reference

> [!TIP]
> **Kurzfassung (DE):** Der Companion lauscht auf Port **47823** (HTTP + WebSocket `/ws`). Jeder Aufruf außer `/health` braucht ein Token (`Authorization: Bearer …`, `X-Token` oder `?token=`). Das **Erweiterungs-Token** gilt nur vom PC selbst und nur mit `chrome-extension://`-Origin; das **Handy-Token** gilt im Netz. SMS-Weiterleitungs-Apps (eigene App, „SMS to URL Forwarder“, Tasker …) schicken an `POST /api/sms` (höchstens 4 KB, höchstens 30 SMS pro Minute und Token; gespeichert werden nur Code, Absender und Dienst, nie der SMS-Text); optional mit HMAC-Signatur im Header `X-Signature` (`smsHmacSecret` in `config.json`). Wer einen Code benutzt hat, meldet `POST /api/codes/<id>/used`; alle Geräte bekommen dann das Ereignis `{"type":"used","id":…}`. Fehler kommen als `{"error":"<code>","message":"…"}`.

Base URL: `http://<host>:47823` — `127.0.0.1` from the PC, the LAN or Tailscale address from the phone. Port and bind address come from `config.json` (`port`, `host`).

All HTTP responses are JSON (`application/json; charset=utf-8`) with `Cache-Control: no-store`. Request bodies are limited to **4 KB** for `POST /api/sms` and **64 KB** for everything else.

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

Both tokens live in `%USERPROFILE%\.code-autofill\config.json`. Print them with `codehop-companion setup tokens` (extension) and `codehop-companion setup phone` (phone).

## Endpoints

| Method | Path | Client | Purpose |
|---|---|---|---|
| `GET` | [`/health`](#get-health) | anyone | Liveness check |
| `POST` | [`/api/sms`](#post-apisms) (alias `/sms`) | phone | Submit an SMS |
| `GET` | [`/api/codes`](#get-apicodes) | both | Current codes |
| `GET` | [`/api/wait`](#get-apiwait) | both | Long-poll for new codes and `used` events |
| `POST` | [`/api/codes/{id}/used`](#post-apicodesidused) | both | Mark a code as used |
| `POST` | [`/api/nudge`](#post-apinudge) | both | "A code field is open" |
| `POST` | [`/api/used`](#post-apiused-legacy) | both | Mark a code as used (legacy) |
| `GET` | [`/api/status`](#get-apistatus) | extension | Source status |
| `POST` | [`/api/update`](#post-apiupdate) | extension | Check for an update now and install it |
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
  "finance": false,
  "confidence": 1,
  "receivedAt": 1764795600000,
  "expiresAt": 1764796200000,
  "used": false
}
```

| Field | Type | Meaning |
|---|---|---|
| `id` | string (UUID) | Random per code. Use it for `POST /api/codes/{id}/used`. |
| `code` | string | The code to enter. |
| `source` | `"sms"` \| `"gmail"` \| `"outlook"` | Where it came from. |
| `from` | string | SMS sender, or `Name <address>` for mail. |
| `serviceId`, `serviceName` | string \| null | Matched service from the [service table](services.md), or `null`. |
| `domains` | string[] | Login domains where the code may be filled. Empty = unknown origin. |
| `autoSubmit` | boolean | `true` = trusted for automatic fill + submit on a matching page. See the [decision table](how-it-works.md#auto-submit-decision-table). |
| `finance` | boolean | `true` = bank/payment service or TAN/payment wording in the message. Such a code is never filled, submitted or copied without a click; `autoSubmit` is then always `false`. Added in 1.2. |
| `confidence` | number 0–1 | Extraction confidence (`1` for WebOTP format, `0.5` for keyword-less fallback). |
| `receivedAt`, `expiresAt` | number (ms since epoch) | `expiresAt` = `receivedAt` + 10 min. |
| `used` | boolean | `true` once any client marked it used. A used code is still listed by `/api/codes` and still expires at `expiresAt`; `/api/wait` no longer returns it. |

The code object carries **no message text**: no SMS text, no mail subject or body, no excerpt of them. Of a message the companion keeps only the code, the sender and the matched service, in memory, for 10 minutes.

> [!NOTE]
> Up to Codehop 1.1 the object had a `preview` field (the first 80 characters of the subject or SMS text). It is gone; use `serviceName` / `from` as the label and `finance` instead of searching the text for TAN wording.

### Errors

Every error response has the same shape:

```json
{ "error": "invalid_signature", "message": "The X-Signature header is missing or does not match the request body." }
```

`error` is a stable snake_case code: branch on it (or on the HTTP status). `message` is English text for humans and may change; it is not localized.

| Status | `error` | When |
|---|---|---|
| `400` | `missing_text` | `/api/sms` without message text. |
| `401` | `unauthorized` | Missing/wrong token, or extension token from a non-loopback address / foreign origin. |
| `401` | `invalid_signature` | HMAC signature missing or wrong (only when `smsHmacSecret` is set). |
| `403` | `origin_not_allowed` | Request from a web page `Origin` other than the extension or a loopback page, even with a valid token. |
| `403` | `phone_only` | Extension token on `/api/sms`. |
| `403` | `extension_only` | Phone token on `/api/status` or `/api/update`. |
| `404` | `not_found` | Unknown path or method. |
| `404` | `code_not_found` | `POST /api/codes/{id}/used` with an id that never existed or has expired. |
| `413` | `too_large` | Request body over 4 KB (`/api/sms`) or 64 KB (other endpoints). The body is read and discarded up to 64 KB past the limit, so the client receives this answer; the connection is then closed (`Connection: close`). Even larger bodies are cut off with a connection reset. |
| `429` | `rate_limited` | More than 30 `POST /api/sms` within 60 seconds for the same token. `Retry-After` gives the seconds to wait. Other endpoints are not limited. |
| `500` | `internal` | Unexpected error. |

> [!NOTE]
> Up to Codehop 1.1 the `error` values were free text, partly German (`"text fehlt"`, `"Signatur ungültig"`, `"nur Handy"`, `"nur Erweiterung"`, `"not found"`, `"origin not allowed"`). The HTTP status codes did not change, except `too_large`, which was `500` and is `413` since 1.2. The Codehop Android app and extension only look at the status (any non-2xx other than `401`/`403` is a generic error for them), so they are not affected.

---

### `GET /health`

No authentication.

```json
{ "ok": true, "version": "2.0.0" }
```

`version` is the companion's version (since 2.0.0; older companions answer `{ "ok": true }`). The self-update uses it to see that the new version is running.

### `POST /api/sms`

Submit one SMS. Phone token only. Alias: `POST /sms`.

Limits and data handling:

- **Phone token only.** No token or a wrong one is `401 unauthorized`; the extension token is `403 phone_only`.
- **Body at most 4 KB** (a long multi-part SMS is well below that). Larger bodies get `413 too_large`.
- **At most 30 requests per minute per token** (sliding window). The 31st gets `429 rate_limited` with a `Retry-After` header and is not processed. Requests with a wrong token are `401` and do not count.
- **The SMS text is discarded right after the code is extracted.** Only the code, the sender and the matched service are kept (in memory, 10 minutes); the raw request body is zeroed. The response and every later API answer contain no part of the text.

The body may be **JSON** or **`application/x-www-form-urlencoded`**. Field names are normalized so most SMS forwarders work without a custom template:

| Meaning | Accepted field names (first non-empty wins) |
|---|---|
| Sender | `from`, `sender`, `phoneNumber`, `address`, `number`, `originatingAddress` |
| Text **(required)** | `text`, `message`, `body`, `msg`, `content` |
| Received time | `receivedAt`, `timestamp`, `sentStamp`, `receivedStamp`, `date` — epoch **ms** or **seconds** (values < 10¹² are treated as seconds), or a date string in ISO 8601 / RFC 3339 or RFC 2822 form. Default: now. |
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

You don't need the Codehop Android app to feed SMS codes. Any app that can POST an SMS to a URL works.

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

Restart the companion. From then on, every `POST /api/sms` (from **any** client, including the Codehop app) must carry:

```text
X-Signature: hex( HMAC-SHA256( smsHmacSecret, <raw request body bytes> ) )
```

- Computed over the **exact raw body** as sent — re-serializing JSON changes the bytes.
- Hex, case-insensitive.
- A missing or wrong signature returns `401` with `"error": "invalid_signature"`.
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
| `after` | Recommended (since 1.2). The `now` of the previous answer. Returns unused codes that reached the companion at or after that time, and `used` events from then on. Default: not set, `since` applies. |
| `since` | Older cursor, used when `after` is missing. Epoch ms. Only codes with `receivedAt > since` and `used == false` are returned, and only `used` events for codes marked used after `since`. Default `0`. |

- If matching codes or events already exist, the response is immediate.
- Otherwise the request is held open for up to **45 seconds** and answered as soon as the next new code arrives or the next code is marked used (or with empty lists on timeout). Changes of the same moment, such as a new code and a `used` event, come in one answer.
- Send the returned `now` as the next `after`. `since` compares the code's own time (`receivedAt` is the time the mail or SMS was received), and a mail can reach the companion seconds later than that; a client that polled in between would not get it with `since`. With `after` nothing is lost; something added in the same millisecond as `now` can come a second time, so keep codes and events by `id`.
- Clients that must also talk to older companions send both: `?since=…&after=…`.

```json
{
  "codes": [ { "id": "…", "code": "482913", "…": "…" } ],
  "events": [ { "type": "used", "id": "6f1c2a7e-3b0d-4d5e-9a51-2c8f7b4e1d90" } ],
  "now": 1764795612345
}
```

`events` has the same objects as the WebSocket [`used` message](#websocket-ws); remove or grey out those codes. Clients that only read `codes` and `now` (Codehop Android up to 1.1) keep working: for them a `used` event is just a poll that returns no codes.

```bash
curl "http://192.168.1.20:47823/api/wait?after=0" -H "Authorization: Bearer <PHONE_TOKEN>"
```

### `POST /api/nudge`

Tell the companion that a code field is open, so mail sources check **now**: Gmail sends an IMAP `NOOP`; Outlook polls every 3 s for the next 2 minutes. Nudges within 2 s of each other are ignored.

```json
{ "hostname": "login.live.com" }
```

Response: `{ "ok": true }`. `hostname` is only used for the log.

### `POST /api/codes/{id}/used`

Mark a code as used, so every other device learns it. No body. Both tokens may call it.

```bash
curl -X POST http://127.0.0.1:47823/api/codes/6f1c2a7e-3b0d-4d5e-9a51-2c8f7b4e1d90/used \
  -H "Authorization: Bearer <TOKEN>"
```

```json
{ "ok": true, "code": { "id": "6f1c2a7e-…", "code": "482913", "used": true, "…": "…" } }
```

- **Idempotent.** Marking an already used code again returns the same `200` response. Only the first call broadcasts.
- The first call sends `{ "type": "used", "id": "…" }` to every connected WebSocket client and to every pending or following `/api/wait` poll (in `events`).
- A used code is still returned by `/api/codes` (with `"used": true`) and still disappears 10 minutes after `receivedAt`. Marking it used does not extend or shorten that.
- `404` with `"error": "code_not_found"` when the id is unknown or the code has already expired.

### `POST /api/used` (legacy)

Older form of [`POST /api/codes/{id}/used`](#post-apicodesidused), kept for clients up to 1.1. Same effect and broadcast, but it always answers `{ "ok": true }`, also for unknown ids. New clients should use `/api/codes/{id}/used`.

```json
{ "id": "6f1c2a7e-3b0d-4d5e-9a51-2c8f7b4e1d90" }
```

### `GET /api/status`

Extension token only.

```json
{
  "sources": [
    { "folder": "gmail/all", "state": "ready (IDLE)", "error": null },
    { "folder": "gmail/spam", "state": "ready (IDLE)", "error": null },
    { "folder": "outlook", "state": "ready", "error": null }
  ],
  "codes": 1
}
```

`state` is display text in the companion's language (English by default, German when the system locale is German or `CODEHOP_LANG=de`): `starting`, `connecting`, `ready` / `ready (IDLE)`, `fast (code field open)`, `disconnected` (*retrying*), `missing` (*folder not visible via IMAP*), `error` — in German `startet`, `verbindet`, `bereit` / `bereit (IDLE)`, `schnell (Code-Feld offen)`, `getrennt`, `fehlt`, `Fehler`. Show it, don't branch on it. `error` carries the last error message or `null`.

### `POST /api/update`

Extension token only, so only from this PC. `codehop-companion update` calls it when a companion is running. The companion checks the latest GitHub release now (signed manifest, newer version), downloads and verifies the program and answers once that is done; any body is ignored. With `"result": "installing"` it then closes its server and restarts as the new version, so the connection may close right after the answer. A request is honoured even with `"autoUpdate": false`.

```json
{ "ok": true, "current": "2.0.0", "result": "installing", "latest": "2.0.1", "reason": null }
```

| `result` | Meaning |
|---|---|
| `current` | `current` is the newest version (`latest` is the release's version). |
| `installing` | `latest` is downloaded and verified; the companion restarts with it now. Poll `GET /health` for the new `version`. |
| `postponed` | `latest` is downloaded and verified, but a code is waiting; it is installed once the code is used or expired. |
| `failed` | The check, the signature, the download or the write access failed; `reason` says why (English). |
| `unavailable` | No updates for this build (updates are published for the Windows x64 companion only). |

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
| `used` | `{ "type":"used", "id":"…" }` | A client marked a code as used (first time only). Clients that don't know this type ignore it. |
| `pong` | `{ "type":"pong" }` | Reply to `ping`. |

**Client to server**

| `type` | Payload | Effect |
|---|---|---|
| `nudge` | `{ "type":"nudge", "hostname":"login.live.com" }` | Same as `POST /api/nudge`. |
| `used` | `{ "type":"used", "id":"…" }` | Same as `POST /api/codes/{id}/used`, without a reply. |
| `ping` | `{ "type":"ping" }` | Server answers `pong`. |

The server sends a WebSocket-level ping every **20 s** and terminates connections that didn't answer the previous one. The extension additionally sends an application `ping` every 20 s, which keeps Chrome's MV3 service worker alive (Chrome 116+).

## Minimal client example (Node.js 22 or later)

```js
// Prints every new code. Run on the PC with the extension token,
// or anywhere with the phone token (then use the LAN address).
const token = process.env.CODEHOP_TOKEN;
const ws = new WebSocket(`ws://127.0.0.1:47823/ws?token=${encodeURIComponent(token)}`);
ws.onmessage = (ev) => {
  const msg = JSON.parse(ev.data);
  if (msg.type === 'code') console.log(`${msg.code.serviceName ?? msg.code.from}: ${msg.code.code}`);
};
```

> [!IMPORTANT]
> This example is a separate script and needs Node.js; the companion itself does not. Node's built-in `WebSocket` (Node 22+) sends no `Origin` header, so the extension token works from loopback. Any program running as your Windows user can do the same — the companion trusts the local machine.
