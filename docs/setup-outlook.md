# Set up Outlook.com / Hotmail

> [!TIP]
> **Kurzfassung (DE):** Am einfachsten in der Android-App oder in der Chrome-Erweiterung **„Mit Microsoft anmelden“** wählen. Dann ist weder eine eigene App-Registrierung noch der Companion nötig; gelesen wird nur lesend (`Mail.Read`). Das funktioniert ab Version 1.2.0. Alternativ den Companion nutzen: Microsoft lässt persönliche Postfächer (outlook.com, hotmail, live) nur per OAuth lesen – IMAP mit Passwort geht nicht mehr. Deshalb einmalig eine eigene, kostenlose App registrieren: In [entra.microsoft.com](https://entra.microsoft.com) unter *App-Registrierungen > Neue Registrierung* „**Nur persönliche Microsoft-Konten**“ und die Umleitungs-URI „Öffentlicher Client/nativ“ `http://localhost` wählen. Unter *Authentifizierung* „Öffentliche Clientflows zulassen“ auf **Ja** stellen. Unter *API-Berechtigungen* Microsoft Graph, delegiert, `Mail.Read` und `offline_access` hinzufügen. Die Anwendungs-ID kopieren, `npm run setup -- outlook` ausführen und mit dem angezeigten Gerätecode anmelden. Landest du im Verzeichnis „Microsoft Services“, zuerst ein kostenloses Azure-Konto anlegen.

There are two ways to connect a personal Microsoft mailbox (outlook.com, hotmail.com, live.com, msn.com). Use one of them, not both for the same account.

| | Direct sign-in | Through the companion |
|---|---|---|
| **Where** | Android app and Chrome extension | Companion on a Windows PC |
| **You need** | A personal Microsoft account | A personal Microsoft account, your own free app registration in Microsoft Entra, the companion installed |
| **Access** | Microsoft Graph, `Mail.Read` (delegated) | Microsoft Graph, `Mail.Read` (delegated) |
| **Speed** | App: every 20 s while the screen is on, every 3 s for 2 minutes after a code field or the app opens, not at all with the screen off. Extension: every 3 s for up to 3 minutes after a page shows a code field. | Every 20 s, every 3 s for 2 minutes after a code field opens in Chrome |
| **Status** | Works from version 1.2.0 | Works |

## Option 1: Direct sign-in

**Time:** 1 minute

- **Android app:** open **Accounts** and tap **Sign in with Microsoft**. See [Android setup](setup-android.md#3-sign-in-with-google-or-microsoft).
- **Chrome extension:** open the options, then under **Accounts** click **Sign in with Microsoft**. See [Chrome setup](setup-chrome.md#2-sign-in-with-google-or-microsoft).

Both sign in against `login.microsoftonline.com/consumers` (personal accounts only) with OAuth 2.0 and PKCE, and read **Inbox** and **Junk Email** with the delegated scope `Mail.Read`. Nothing is marked as read, moved or deleted. Codes found in Junk Email are only suggested, never auto-submitted. To disconnect, sign out in the app or extension and remove the app at [account.live.com/consent/Manage](https://account.live.com/consent/Manage).

From version 1.2.0, the app and the extension use the project's own Microsoft Entra registration (a public client, personal accounts only). Microsoft shows its name, Codehop, on the consent screen. If you prefer your own registration, enter its application ID under **Advanced**; it takes precedence over the built-in one. See [Use your own OAuth client IDs](own-oauth-client.md#microsoft).

## Option 2: Through the companion

**Time:** 5–10 minutes, once · **You need:** a personal Microsoft account (outlook.com, hotmail.com, live.com, msn.com), the companion installed

### Why an app registration?

Microsoft has turned off password-based sign-in (Basic Auth) for IMAP/POP on Outlook.com accounts. App passwords don't help either. The only supported way for a third-party program to read your mailbox is **OAuth 2.0 with Microsoft Graph**, and OAuth needs an *application ID*.

For the companion, Codehop doesn't ship a shared ID. You register your own — it is free, has no client secret, and means:

- no third party sits between Microsoft and your PC,
- you can see and revoke exactly this app's access at any time,
- nothing breaks if someone else's registration gets blocked.

### How it works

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

### 1. Open the Entra admin center and check the directory

1. Open [entra.microsoft.com](https://entra.microsoft.com) and sign in with the **same personal Microsoft account** whose mailbox you want to read.
2. Look at the directory name in the top-right corner (under your account name).

> [!IMPORTANT]
> **If it says "Microsoft Services"**, you are a guest in Microsoft's own consumer directory and cannot register apps there.
> Create a free Azure account at [azure.microsoft.com/free](https://azure.microsoft.com/free) with the same Microsoft account. This creates your own directory, usually called **Default Directory**. The sign-up may ask for phone and card verification; the app registration itself costs nothing.
> Back in Entra, switch to it via **Settings** (gear icon) > **Directories + subscriptions** (or the directory switcher), then continue.

### 2. Register the app

1. Go to **Identity > Applications > App registrations > New registration** (search for "App registrations" if the menu looks different).
2. Fill in:

   | Field | Value |
   |---|---|
   | **Name** | `Codehop` (anything works) |
   | **Supported account types** | **Personal Microsoft accounts only** |
   | **Redirect URI** | Platform **Public client/native (mobile & desktop)**, URI `http://localhost` |

3. Click **Register**.

> [!WARNING]
> "Personal Microsoft accounts only" is essential. The companion signs in via the `/consumers` endpoint; any other account type fails with `AADSTS9002331` or similar. Changing the account type later is fiddly — re-registering is faster.

### 3. Allow public client flows

The device-code login has no client secret, so the app must be marked as a public client:

1. In your app, open **Authentication**.
2. Under **Advanced settings**, set **Allow public client flows** to **Yes**.
3. Click **Save**.

Skipping this causes `AADSTS7000218`.

### 4. Add Graph permissions

1. Open **API permissions > Add a permission > Microsoft Graph > Delegated permissions**.
2. Tick **`Mail.Read`** and **`offline_access`**, then **Add permissions**.
3. `User.Read` is pre-added; you can leave it.

No admin consent is needed for personal accounts — you consent yourself during sign-in.

### 5. Copy the Application (client) ID

On the app's **Overview** page, copy **Application (client) ID** — a GUID like `00000000-0000-0000-0000-000000000000`. (Not the *Object ID*, not the *Directory ID*.)

### 6. Run the setup and sign in

```powershell
cd companion
npm run setup -- outlook
```

1. At `Application ID:`, paste the client ID.
2. The companion prints a device-code message:

   ```text
   To sign in, use a web browser to open the page https://microsoft.com/devicelogin
   and enter the code XXXXXXXXX to authenticate.
   ```

3. Open the page, enter the code, sign in with your Outlook account, and accept the permission prompt.
4. The setup confirms with `OK: Signed in as you@outlook.com. The sign-in stays stored encrypted.`

Then start the companion with `npm start`. The log shows `[outlook]` status lines; the state `ready` means it is polling normally, `fast (code field open)` means fast polling while a code field is open in Chrome. Run `npm run doctor` for a read-only check of the whole setup.

The companion's prompts and log lines are in English by default and in German when the system locale is German; set `CODEHOP_LANG=en` or `CODEHOP_LANG=de` to choose. This guide quotes the English text.

## Troubleshooting

The table below applies to the companion. For direct sign-in, see the troubleshooting sections of the [Android](setup-android.md#troubleshooting) and [Chrome](setup-chrome.md#troubleshooting) guides.

| Message | Meaning | Fix |
|---|---|---|
| **`AADSTS9002331`** | The registration's account type doesn't match the `/consumers` endpoint. | Register the app with **Personal Microsoft accounts only** (step 2). |
| **`AADSTS7000218`** — *request body must contain `client_assertion` or `client_secret`* | Public client flows are off. | Set **Allow public client flows = Yes** and save (step 3). |
| `That does not look like an application ID` | The pasted value isn't a GUID. | Copy the **Application (client) ID** from *Overview*. |
| `Not signed in - run "npm run setup"` | No account in the token cache. | Run `npm run setup -- outlook`. |
| `Sign-in expired - run "npm run setup -- outlook"` | Refresh token expired or revoked (e.g. after a password change or revoking consent). | Sign in again with `npm run setup -- outlook`. |
| `Microsoft is throttling (429), waiting 30s` | Graph is throttling. | Nothing; the companion waits and resumes. |
| `Graph 401` / `Graph 403` | Token lacks `Mail.Read`. | Check step 4, then sign in again. |
| You can't find **App registrations** or get *access denied* | You are in the *Microsoft Services* directory. | See step 1. |

### Work or school accounts

This guide is for **personal** accounts. Microsoft 365 work/school mailboxes use a different authority and usually require admin consent; they are not supported by the current code, neither through the companion nor by direct sign-in.

### Revoke access

- **Your consent:** open [account.live.com/consent/Manage](https://account.live.com/consent/Manage), select the app (the name you gave your registration, or the app name shown during direct sign-in) and remove it.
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
