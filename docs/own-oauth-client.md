# Use your own OAuth client IDs

> [!TIP]
> **Kurzfassung (DE):** Wer die Warnung „Google hat diese App nicht überprüft“ und die Begrenzung auf 100 Konten umgehen will, legt ein eigenes Google-Cloud-Projekt an. Am einfachsten im **Personal-Modus** (nur dein eigenes Google-Konto, keine Warnung, keine Überprüfung, keine Begrenzung). Für die Chrome-Erweiterung einen Client vom Typ **Webanwendung** mit der Weiterleitungs-URL aus **Erweitert > Eigene OAuth-Client-IDs** anlegen. Für die Android-App einen Client vom Typ **Android** (Paketname `click.henrik.codeautofill`, SHA-1 deines Signaturschlüssels, benutzerdefiniertes URI-Schema aktiviert) – das geht nur mit einer selbst signierten Version der App, weil Google jedes Paar aus Paketname und SHA-1 nur in einem Projekt zulässt. Für Microsoft eine App-Registrierung „Nur persönliche Microsoft-Konten“ mit den Plattformen „Mobil- und Desktopanwendungen“ (`click.henrik.codeautofill://auth`) und „Single-Page-Anwendung“ (Weiterleitungs-URL der Erweiterung). Die Client-IDs dann unter **Erweitert** in App und Erweiterung eintragen.

The Android app and the Chrome extension ship with the project's own public OAuth clients: a Google Cloud project named "Codehop" and a Microsoft Entra app named "Codehop". You can replace either one with a client that you register yourself. Your client ID takes precedence over the built-in one.

**Why you might want to:**

- **Google has not verified Codehop yet.** Reading Gmail needs `gmail.readonly`, a restricted scope. Until Google's verification is complete, Google shows *"Google hasn't verified this app"* during sign-in and lets at most 100 new users sign in to an unverified app in total ([Google: Unverified apps](https://support.google.com/cloud/answer/7454865)). If that cap is reached, Google refuses new sign-ins with the built-in client.
- **You want to depend on nobody else's registration.** With your own client, no one else can revoke or change the app you signed in to.

Nothing else changes: the scopes stay read-only, the tokens stay on your device, and Codehop still talks only to Google and Microsoft.

## Contents

- [What you register](#what-you-register)
- [Google](#google)
  - [1. Create the project](#1-create-the-project)
  - [2. Enable the Gmail API](#2-enable-the-gmail-api)
  - [3. Client for the Chrome extension](#3-client-for-the-chrome-extension)
  - [4. Client for the Android app](#4-client-for-the-android-app)
- [Microsoft](#microsoft)
- [Enter the client IDs](#enter-the-client-ids)
- [Troubleshooting](#troubleshooting)

## What you register

| | Android app | Chrome extension |
|---|---|---|
| **Google client type** | Android | Web application |
| **Google redirect** | `click.henrik.codeautofill:/oauth2redirect` (derived from the package name; enable the custom URI scheme) | `https://ejmfiboikpnhbgfejgecdomlmmckoemb.chromiumapp.org/` |
| **Google scopes** | `openid`, `email`, `https://www.googleapis.com/auth/gmail.readonly` | same |
| **Microsoft platform** | Mobile and desktop applications | Single-page application |
| **Microsoft redirect URI** | `click.henrik.codeautofill://auth` | `https://ejmfiboikpnhbgfejgecdomlmmckoemb.chromiumapp.org/` |
| **Microsoft scopes** | `openid`, `email`, `offline_access`, `Mail.Read` | same |
| **Where to enter the ID** | **Show advanced settings** > **Accounts** | **Advanced** > **Custom OAuth client IDs** |

The extension's redirect URL comes from `chrome.identity.getRedirectURL()`. The extension ID is fixed by a public key in its manifest, so the URL above is the same for everyone who installs Codehop from a release or from this repository. The options page shows the exact URL under **Advanced > Custom OAuth client IDs**; if it differs (for example, because you changed the manifest key), register the URL shown there.

None of the clients has a client secret. Google's Android client and Microsoft's public-client and SPA platforms do not use one, and the extension uses Google's implicit flow, which needs none either.

## Google

**Time:** about 10 minutes · **You need:** the Google account whose Gmail you want to read

### 1. Create the project

Choose one of two modes. You cannot switch a project between them later.

| | **Personal** (recommended for one person) | **External, In production** (for a few people, for example a family) |
|---|---|---|
| Who can sign in | Only the Google account that created the project; any other account gets `client_user_mismatch` | Any Google account |
| Unverified-app warning | Not shown | Shown, with your project's name |
| User cap | None | 100 new users in total until verified |
| Refresh-token lifetime | No 7-day limit | No 7-day limit |
| Verification | Not required | Required only if you want to remove the warning and the cap |

Source: [Google: Manage app audience](https://support.google.com/cloud/answer/15549945) and [Google: Unverified apps](https://support.google.com/cloud/answer/7454865).

**Personal mode**

1. Sign in to the [Google Cloud console](https://console.cloud.google.com) with the account whose Gmail Codehop should read.
2. Open the [Personal mode onboarding page](https://console.cloud.google.com/auth/overview/personal). It creates a project in Personal mode and an OAuth client in one step.
3. Create the client for the component you want to use: **Web application** for the extension ([step 3](#3-client-for-the-chrome-extension)) or **Android** for the app ([step 4](#4-client-for-the-android-app)). If the onboarding page does not offer the type you need, finish it and add the client afterwards under **Google Auth Platform > Clients** in the same project.

**External mode**

1. In the [Google Cloud console](https://console.cloud.google.com), create a new project, for example `Codehop personal`.
2. Open **Google Auth Platform** (formerly *OAuth consent screen*) and select **Get started**. Enter an app name and your email address, choose the audience **External**, and finish.
3. Under **Data access**, add the scopes `openid`, `.../auth/userinfo.email` and `https://www.googleapis.com/auth/gmail.readonly`.
4. Under **Audience**, select **Publish app** so that the publishing status is **In production**.

> [!IMPORTANT]
> Do not leave an External project in **Testing**. In Testing, only the listed test users can sign in, and every sign-in that includes Gmail access expires seven days after consent, including its refresh token. Codehop would then ask you to sign in again every week.

When you sign in with an External project, Google still shows *"Google hasn't verified this app"*, now with your own project's name. Select **Advanced** and then **Go to** followed by your app's name.

### 2. Enable the Gmail API

In the same project, open **APIs & Services > Library**, search for **Gmail API** and select **Enable**. Without it, sign-in works but reading mail fails with HTTP 403.

### 3. Client for the Chrome extension

1. Open **Google Auth Platform > Clients** and select **Create client** (skip this if the Personal onboarding already created a web client).
2. Application type: **Web application**. Name: anything, for example `Codehop extension`.
3. Under **Authorized redirect URIs**, add the URL shown in the extension's options under **Advanced > Custom OAuth client IDs**, normally:

   ```text
   https://ejmfiboikpnhbgfejgecdomlmmckoemb.chromiumapp.org/
   ```

   Include the trailing slash. **Authorized JavaScript origins** can stay empty.
4. Select **Create** and copy the **Client ID** (it ends in `.apps.googleusercontent.com`). Ignore the client secret; the extension does not use it.

### 4. Client for the Android app

> [!WARNING]
> Google allows each combination of package name and signing-certificate SHA-1 in only one Google Cloud project ([Google: OAuth client already exists](https://support.google.com/firebase/answer/6401008)). The APK from GitHub Releases is signed with the project's release key, and that combination is already registered in the "Codehop" project. You can therefore register your own Android client only for **a build that you sign with your own key**, for example a build from source. With the release APK, keep the built-in Google client, or read Gmail through the [companion](setup-gmail.md). The Microsoft client has no such restriction.

1. Build and install the app yourself (see [CONTRIBUTING.md](https://github.com/Henner4746/code-autofill/blob/main/CONTRIBUTING.md)). A debug build is signed with your local debug key; a release build with the key in your `keystore.properties`.
2. Get the SHA-1 fingerprint of that key:

   ```powershell
   cd android
   .\gradlew.bat signingReport          # look for "SHA1" under the variant you install
   ```

   or, for the default debug key:

   ```powershell
   keytool -list -v -keystore "$env:USERPROFILE\.android\debug.keystore" -alias androiddebugkey -storepass android -keypass android
   ```

3. Open **Google Auth Platform > Clients**, select **Create client**, and choose the application type **Android**.
4. Fill in:

   | Field | Value |
   |---|---|
   | **Package name** | `click.henrik.codeautofill` |
   | **SHA-1 certificate fingerprint** | the SHA-1 from step 2 |

5. Select **Create**. Then open the new client, expand **Advanced settings** and turn on **Enable custom URI scheme**, then save. The app signs in through the browser and returns through `click.henrik.codeautofill:/oauth2redirect`; without the custom URI scheme, Google rejects the sign-in with `invalid_request`.
6. Copy the **Client ID**.

## Microsoft

**Time:** about 10 minutes · **You need:** a personal Microsoft account (outlook.com, hotmail.com, live.com, msn.com)

1. Open [entra.microsoft.com](https://entra.microsoft.com) and check the directory name in the top-right corner. If it says **Microsoft Services**, you cannot register apps there; create a free directory first, as described in [Set up Outlook.com, step 1](setup-outlook.md#1-open-the-entra-admin-center-and-check-the-directory).
2. Go to **App registrations > New registration**:

   | Field | Value |
   |---|---|
   | **Name** | `Codehop` (anything works) |
   | **Supported account types** | **Personal Microsoft accounts only** |
   | **Redirect URI** | leave empty for now |

3. Select **Register** and copy the **Application (client) ID** from the overview.
4. Open **Authentication** (or **Authentication > Redirect URI configuration**) and add a platform for each component you use:

   | Component | Platform | Redirect URI |
   |---|---|---|
   | Android app | **Mobile and desktop applications** | `click.henrik.codeautofill://auth` (enter it as a custom redirect URI) |
   | Chrome extension | **Single-page application** | `https://ejmfiboikpnhbgfejgecdomlmmckoemb.chromiumapp.org/` |

   Both platforms can live in the same registration, as in the built-in "Codehop" app. The extension needs the **Single-page application** platform: it redeems the authorization code from the browser, which Microsoft allows only for SPA redirect URIs.
5. Open **API permissions**, select **Add a permission > Microsoft Graph > Delegated permissions**, and add `Mail.Read`, `offline_access`, `openid` and `email`. No admin consent is needed for personal accounts; you consent during sign-in.

Microsoft issues refresh tokens for the SPA platform with a lifetime of 24 hours. The extension renews them silently while the browser is signed in to Microsoft, as with the built-in client.

## Enter the client IDs

Sign out of the provider first if you are signed in with the built-in client; a token issued to one client cannot be used with another.

**Android app**

1. Open Codehop and tap **Show advanced settings** (German UI: *Erweiterte Einstellungen anzeigen*).
2. Under **Accounts** (*Konten*), enter the ID in **Own Google client ID (optional)** or **Own Microsoft client ID (optional)** (*Eigene Google-Client-ID*, *Eigene Microsoft-Client-ID*).
3. Move to another field or close the keyboard; the ID is saved when the field loses focus.
4. Under **Accounts** at the top, tap **Sign in with Google** or **Sign in with Microsoft**.

**Chrome extension**

1. Open the extension's options (right-click the toolbar icon > **Options**).
2. Under **Advanced**, expand **Custom OAuth client IDs** (German UI: *Erweitert > Eigene OAuth-Client-IDs*).
3. Enter the ID in **Google (web client)** or **Microsoft (application ID)**.
4. Select **Save**, then **Sign in with Google** or **Sign in with Microsoft** under **Accounts**.

To go back to the built-in clients, clear the field, save, and sign in again.

## Troubleshooting

| Symptom | Cause and fix |
|---|---|
| Google: `Error 400: redirect_uri_mismatch` in the extension | The redirect URI in the web client does not match. Copy the URL shown under **Advanced > Custom OAuth client IDs** exactly, including `https://` and the trailing slash. |
| Google: `Error 400: invalid_request` on Android, mentioning the custom URI scheme | Turn on **Enable custom URI scheme** in the Android client's advanced settings. |
| Google: `Error 401: invalid_client` or `unauthorized_client` on Android | The package name or SHA-1 does not match the installed app. Check that you installed the build signed with the key whose SHA-1 you registered. |
| Google: "The Android package name and fingerprint are already in use" when creating the client | You entered the release key's SHA-1. Register the SHA-1 of your own signing key instead (see the warning in [step 4](#4-client-for-the-android-app)). |
| Google: `Error 403: access_denied` or `client_user_mismatch` | Personal mode: you signed in with a different Google account than the one that created the project. External mode in Testing: the account is not listed as a test user; publish the app instead. |
| Google: sign-in works, but no mail codes arrive and the status mentions HTTP 403 | Enable the Gmail API in the project ([step 2](#2-enable-the-gmail-api)). |
| Google asks you to sign in again after a week | The External project is still in **Testing**. Publish it (**Audience > Publish app**). |
| Microsoft: `AADSTS50011` (redirect URI mismatch) | Add the redirect URI on the right platform: SPA for the extension, Mobile and desktop for the app. |
| Microsoft: `AADSTS9002326` or "Cross-origin token redemption is permitted only for the Single-Page Application client-type" | The extension's redirect URI is registered under **Web** or **Mobile and desktop**. Move it to **Single-page application**. |
| Microsoft: `unauthorized_client`, "The client does not exist or is not enabled for consumers" | The registration does not allow personal accounts. Re-register it with **Personal Microsoft accounts only**. |

Still stuck? Ask in [Discussions](https://github.com/Henner4746/code-autofill/discussions). Never post client secrets, tokens or codes; a client ID alone is public and safe to share.
