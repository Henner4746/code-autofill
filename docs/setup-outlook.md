# Set up Outlook.com / Hotmail

> [!TIP]
> **Kurzfassung (DE):** Microsoft lässt persönliche Postfächer (outlook.com, hotmail, live) nur noch per OAuth lesen – IMAP mit Passwort geht nicht mehr. Deshalb einmalig eine eigene, kostenlose App registrieren: In [entra.microsoft.com](https://entra.microsoft.com) unter *App-Registrierungen > Neue Registrierung* „**Nur persönliche Microsoft-Konten**“ und die Umleitungs-URI „Öffentlicher Client/nativ“ `http://localhost` wählen. Unter *Authentifizierung* „Öffentliche Clientflows zulassen“ auf **Ja** stellen. Unter *API-Berechtigungen* Microsoft Graph, delegiert, `Mail.Read` und `offline_access` hinzufügen. Die Anwendungs-ID kopieren, `npm run setup -- outlook` ausführen und mit dem angezeigten Gerätecode anmelden. Landest du im Verzeichnis „Microsoft Services“, zuerst ein kostenloses Azure-Konto anlegen.

**Time:** 5–10 minutes, once · **You need:** a personal Microsoft account (outlook.com, hotmail.com, live.com, msn.com), the companion installed

> [!NOTE]
> **Planned for 1.1:** sign in with Microsoft directly in the Android app and the Chrome extension, without registering your own app in Entra. This is not available yet; this guide describes the current setup through the companion.

## Why an app registration?

Microsoft has turned off password-based sign-in (Basic Auth) for IMAP/POP on Outlook.com accounts. App passwords don't help either. The only supported way for a third-party program to read your mailbox is **OAuth 2.0 with Microsoft Graph**, and OAuth needs an *application ID*.

Code Autofill doesn't ship a shared ID. You register your own — it is free, has no client secret, and means:

- no third party sits between Microsoft and your PC,
- you can see and revoke exactly this app's access at any time,
- nothing breaks if someone else's registration gets blocked.

## How it works

| | |
|---|---|
| **API** | Microsoft Graph `v1.0`, folders **Inbox** and **Junk Email** |
| **Sign-in** | MSAL device-code flow against `login.microsoftonline.com/consumers` (personal accounts only) |
| **Permissions** | `Mail.Read` (delegated), `offline_access` (refresh token) |
| **Polling** | every **20 s**; for **120 s** after a *nudge* (a code field opened in Chrome), every **3 s** |
| **Headers** | `Authentication-Results` is fetched only for mails that contain a code, for the DMARC/DKIM check |
| **Throttling** | on HTTP 429/503 the companion honors `Retry-After` |
| **Token storage** | `%USERPROFILE%\.code-autofill\msal-cache.bin`, encrypted with Windows DPAPI |

Codes found in **Junk Email** are only suggested, never auto-submitted.

## 1. Open the Entra admin center and check the directory

1. Open [entra.microsoft.com](https://entra.microsoft.com) and sign in with the **same personal Microsoft account** whose mailbox you want to read.
2. Look at the directory name in the top-right corner (under your account name).

> [!IMPORTANT]
> **If it says "Microsoft Services"**, you are a guest in Microsoft's own consumer directory and cannot register apps there.
> Create a free Azure account at [azure.microsoft.com/free](https://azure.microsoft.com/free) with the same Microsoft account. This creates your own directory, usually called **Default Directory**. The sign-up may ask for phone and card verification; the app registration itself costs nothing.
> Back in Entra, switch to it via **Settings** (gear icon) > **Directories + subscriptions** (or the directory switcher), then continue.

## 2. Register the app

1. Go to **Identity > Applications > App registrations > New registration** (search for "App registrations" if the menu looks different).
2. Fill in:

   | Field | Value |
   |---|---|
   | **Name** | `Code Autofill` (anything works) |
   | **Supported account types** | **Personal Microsoft accounts only** |
   | **Redirect URI** | Platform **Public client/native (mobile & desktop)**, URI `http://localhost` |

3. Click **Register**.

> [!WARNING]
> "Personal Microsoft accounts only" is essential. The companion signs in via the `/consumers` endpoint; any other account type fails with `AADSTS9002331` or similar. Changing the account type later is fiddly — re-registering is faster.

## 3. Allow public client flows

The device-code login has no client secret, so the app must be marked as a public client:

1. In your app, open **Authentication**.
2. Under **Advanced settings**, set **Allow public client flows** to **Yes**.
3. Click **Save**.

Skipping this causes `AADSTS7000218`.

## 4. Add Graph permissions

1. Open **API permissions > Add a permission > Microsoft Graph > Delegated permissions**.
2. Tick **`Mail.Read`** and **`offline_access`**, then **Add permissions**.
3. `User.Read` is pre-added; you can leave it.

No admin consent is needed for personal accounts — you consent yourself during sign-in.

## 5. Copy the Application (client) ID

On the app's **Overview** page, copy **Application (client) ID** — a GUID like `00000000-0000-0000-0000-000000000000`. (Not the *Object ID*, not the *Directory ID*.)

## 6. Run the setup and sign in

```powershell
cd companion
npm run setup -- outlook
```

1. At `Anwendungs-ID:` (*application ID*), paste the client ID.
2. The companion prints a device-code message:

   ```text
   To sign in, use a web browser to open the page https://microsoft.com/devicelogin
   and enter the code XXXXXXXXX to authenticate.
   ```

3. Open the page, enter the code, sign in with your Outlook account, and accept the permission prompt.
4. The setup confirms with `OK: Angemeldet als you@outlook.com` (*signed in as …*).

Then start the companion with `npm start`. The log shows `[outlook]` status lines; the state `bereit` means *ready*, `schnell (Code-Feld offen)` means *fast polling, code field open*.

## Troubleshooting

| Message | Meaning | Fix |
|---|---|---|
| **`AADSTS9002331`** | The registration's account type doesn't match the `/consumers` endpoint. | Register the app with **Personal Microsoft accounts only** (step 2). |
| **`AADSTS7000218`** — *request body must contain `client_assertion` or `client_secret`* | Public client flows are off. | Set **Allow public client flows = Yes** and save (step 3). |
| `Das sieht nicht wie eine Anwendungs-ID aus` | The pasted value isn't a GUID. | Copy the **Application (client) ID** from *Overview*. |
| `Nicht angemeldet – "npm run setup" ausführen` | No account in the token cache. | Run `npm run setup -- outlook`. |
| `Anmeldung abgelaufen – "npm run setup -- outlook" ausführen` | Refresh token expired or revoked (e.g. after a password change or revoking consent). | Sign in again with `npm run setup -- outlook`. |
| `Microsoft drosselt (429), warte 30s` | Graph is throttling. | Nothing; the companion waits and resumes. |
| `Graph 401` / `Graph 403` | Token lacks `Mail.Read`. | Check step 4, then sign in again. |
| You can't find **App registrations** or get *access denied* | You are in the *Microsoft Services* directory. | See step 1. |

### Work or school accounts

This guide is for **personal** accounts. Microsoft 365 work/school mailboxes use a different authority and usually require admin consent; they are not supported by the current code.

### Revoke access

- **Your consent:** open [account.live.com/consent/Manage](https://account.live.com/consent/Manage), select *Code Autofill* and remove it.
- **The app itself:** delete the registration in Entra.
- **Locally:** delete `%USERPROFILE%\.code-autofill\msal-cache.bin` and set `"outlook": { "enabled": false }` in `config.json`.

### Tuning

In `%USERPROFILE%\.code-autofill\config.json`:

```json
{
  "outlook": { "enabled": true, "clientId": "00000000-0000-0000-0000-000000000000", "pollSeconds": 20 },
  "burst": { "seconds": 120, "intervalSeconds": 3 }
}
```

Lower intervals mean faster codes but more Graph requests. Stay well above 1 s to avoid throttling.

---

Next: [Gmail](setup-gmail.md) · [Chrome extension](setup-chrome.md) · [Android](setup-android.md)
