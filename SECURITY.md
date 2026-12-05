# Security Policy

Codehop (formerly Code Autofill) handles one-time codes, the second factor
that protects your accounts. Security is the product, not a feature. This
document describes what the design protects against, what it does not, and
how to report a problem.

## Supported versions

| Version | Supported |
| ------- | --------- |
| 2.0.x   | Yes       |
| < 2.0   | No        |

Only the latest release receives fixes. The Android app, the Chrome extension
and the companion share one version number.

## Reporting a vulnerability

**Do not open a public issue for security problems.**

Report privately through GitHub Security Advisories: open the **Security** tab
of this repository and choose **Report a vulnerability**, or go directly to
<https://github.com/Henner4746/code-autofill/security/advisories/new>.

Please include:

- affected component (`companion`, `extension`, `android`, or the shared
  Rust code in `rust/`) and version
- steps to reproduce, or a proof of concept
- impact: what an attacker gains and what they need beforehand

What to expect:

- acknowledgement within **7 days**
- an assessment and a fix plan within **30 days** for confirmed issues
- credit in the advisory and `CHANGELOG.md`, unless you prefer to stay anonymous

Never include real codes, tokens, app passwords or personal messages in a
report. Redacted samples are enough.

## Design summary

- Everything runs on your own devices. There is no Codehop server, no
  Codehop account and no telemetry. The app and the extension talk only to
  Google and Microsoft; the optional companion runs on your own PC.
- Codes live **only in RAM** and expire after **10 minutes**. They are never
  written to disk. In the extension, `chrome.storage.session` counts as RAM.
  Logs show at most the first two characters of a code plus a fixed mask,
  and never a subject, SMS or mail body.
- Mail access is **read-only**: direct sign-in requests `gmail.readonly` and
  `Mail.Read` only; the companion opens Gmail with IMAP `EXAMINE` and uses
  `Mail.Read` for Outlook. Nothing is marked as read, moved or deleted.
- Sign-in tokens on the phone are encrypted with **AES-256-GCM** under a key
  held in the **Android Keystore**. In Chrome, access tokens stay in
  `chrome.storage.session`; the account and the Microsoft refresh token are
  kept in `chrome.storage.local`.
- Companion secrets (Gmail app password, Microsoft sign-in with its refresh
  token) are encrypted with **Windows DPAPI**, bound to your Windows user, in
  `secrets.bin` and `msal-cache.bin` in `%USERPROFILE%\.code-autofill`.
  Microsoft access tokens stay in the companion's memory.
- Auto-fill **and** auto-submit happen only when every check passes. Anything
  less becomes a suggestion that needs a click.
- The companion **updates itself only with signed releases**: the release's
  `update.json` must carry an Ed25519 signature by a key built into the
  program, and the downloaded file must match the signed size and SHA-256.
  See [threat 8](#8-companion-updates).
- The Android APK from GitHub **offers only signed updates**: the same signed
  `update.json`, size and SHA-256 checks, and Android itself installs an
  update only with the installed app's signing certificate and after the user
  confirms. Only the APK signed with the release key has this updater. See
  [threat 9](#9-android-app-updates).

## Threat model

### 1. Phishing and adversary-in-the-middle (AiTM) pages

*Threat:* you are on `examp1e-login.com`, a proxy that relays your real login
to `example.com`. You request a code, and the tool fills it into the phishing
page.

*Mitigations:*

- Each code is bound to the service it came from: SMS sender ID, verified mail
  domain or WebOTP origin (`@example.com #123456`).
- Codes are filled and submitted only when the **top-level tab's host** is one
  of that service's login domains or a subdomain of one. Frames cannot claim a
  different origin; a Microsoft login iframe inside a foreign page does not
  count as Microsoft.
- Codes for a different service than the current page are **masked** with a
  warning and need two deliberate clicks to reveal.
- Look-alike domains do not match: hosts are compared label by label
  (`login.live.com` matches `live.com`, `live.com.evil.example` does not), not
  by substring. Registrable domains come from the full Public Suffix List,
  built into the shared Rust code (`codehop-core`) that the app, the
  extension and the companion all use.

*Residual risk:* if you click through the warning, the code is filled. A
phishing page on a domain that legitimately belongs to the service (for
example, a compromised subdomain) is out of scope.

### 2. Spoofed SMS and mail senders

*Threat:* an attacker sends a message that looks like it comes from your bank
or from Microsoft, to get a code accepted for the wrong site.

*Mitigations:*

- **Mail:** a sender is trusted only if the **topmost** `Authentication-Results`
  header, the one added by your own mail provider, shows DMARC or DKIM `pass`
  for the `From` domain. Headers added further down by the sender are ignored.
- Freemail senders (`@gmail.com`, `@outlook.com`, ...) never map to a service.
- Messages from the **spam folder** are offered as suggestions only.
- **SMS:** alphanumeric sender IDs are mapped to services. Ambiguous sender
  names (shared by two services) are ignored. Numeric short codes identify
  nothing and fall back to keyword matching.
- **Banking, payment and TAN codes are never auto-submitted.** This applies to
  finance services and to any message containing transaction or payment
  wording.
- The Android app, the extension and the companion apply the **same rules**:
  since 2.0 all three use one Rust implementation (`codehop-core`), through a
  native library on Android, WebAssembly in the extension and the companion
  executable, tested against the shared cases in `shared/fixtures/`. On the
  phone, spam, unverified and finance codes are never copied automatically,
  never shown as heads-up notifications and never offered above the keyboard.

*Residual risk:* SMS sender IDs are not authenticated by the mobile network
and can be spoofed in many countries. The origin check limits the damage: a
spoofed code can only be offered on the spoofed service's own domains.

### 3. LAN exposure

*Threat:* another device on your network talks to the companion (default
`0.0.0.0:47823`) to read codes or inject fake SMS.

*Mitigations:*

- Every request needs a bearer token (192-bit random). Comparison is
  constant-time.
- The **extension token** is accepted only from **loopback** and only with a
  `chrome-extension://` origin. A web page cannot use it, and neither can a
  device on the LAN.
- The **phone token** can submit SMS and wait for codes, but cannot read the
  companion status. `POST /api/sms` accepts at most 4 KB per request and 30
  requests per minute per token, and the SMS text is discarded right after
  the code is extracted.
- Optional **HMAC-SHA256** signature (`X-Signature` header) for third-party SMS
  forwarder apps.
- The setup suggests a Windows firewall rule for the **private** network
  profile only.

*Residual risk:* traffic on the LAN is plain HTTP. Someone who can sniff your
network can read the phone token and codes in transit. Use a trusted network,
or **Tailscale** (WireGuard-encrypted) for access outside your home. If you do
not use the Android app, set `"host": "127.0.0.1"` in `config.json`.

### 4. Malicious local process

*Threat:* malware running as your Windows user.

*Not protected.* A process with your user rights can decrypt DPAPI secrets,
read `config.json` including the tokens, connect to the companion over
loopback, and read your mail directly. No local tool can defend against that.
Codehop does not make this situation worse in any meaningful way: such
malware already has your mailbox and browser.

### 5. Malicious websites and browser extensions

- Web pages cannot reach the companion: they do not know the token, and the
  extension token is bound to a `chrome-extension://` origin.
- The suggestion bar renders in a **closed shadow root**, so page scripts
  cannot read masked codes from the DOM.
- A page *can* read a code after it has been filled into its own input field.
  That is inherent to filling forms and why the origin check exists.
- Other installed extensions with broad host permissions can observe pages the
  same way. Keep your extension list short.

### 6. Android device

- Codes in received SMS are recognized on the phone. If you pair the app with
  the companion, SMS that contain a code are also forwarded to it,
  authenticated with the phone token, and only to a local, private or
  Tailscale address that you confirm.
- Code notifications hide the digits on the lock screen. The Quick Settings
  tile shows a code's service and age, never its digits.
- Mail sign-in tokens are encrypted with a key that never leaves the Android
  Keystore. Signing out deletes them; revoke access at Google or Microsoft as
  well if the phone is lost.
- Copying a code to the clipboard makes it visible to the keyboard and to
  apps that can read the clipboard (restricted on Android 10+). Copied codes
  are marked as sensitive, so Android hides them in clipboard previews, and
  are cleared from the clipboard when they expire or are used on another
  device.
- Pairing data is passed via a local `adb` deep link or typed in by hand, not
  over the network. The app shows the target address and asks for
  confirmation before it pairs. It accepts only loopback, private LAN and
  Tailscale hosts over http(s), without user info, query or fragment, and a
  token of at least 16 characters; a link from a web page or another app
  pointing anywhere else is refused.

### 7. OAuth client IDs

- The app and the extension use public OAuth clients. A public client ID is
  not a secret; PKCE (app, Microsoft in Chrome) and the fixed redirect URI
  tied to the package name or the extension ID protect the sign-in.
- From version 1.2.0, builds contain the maintainer's client IDs: a Google
  project "Codehop" (an Android client bound to the package name and the
  release signing key, and a web client for the extension ID) and a Microsoft
  Entra app "Codehop" for personal accounts. Google has not yet verified the
  app for the restricted `gmail.readonly` scope, so Google shows an
  unverified-app warning. A client ID you enter under **Advanced** takes
  precedence; it belongs to your own Google or Microsoft project, and you
  control its consent screen and its revocation.

### 8. Companion updates

*Threat:* someone gets a modified companion onto your PC through the update
channel: a compromised GitHub account or release, a network attacker, a
downgrade to an older version with a known flaw, or a file swapped on disk.

*Mitigations:*

- The companion checks the latest **published** release only (never a draft
  or a pre-release) on `api.github.com` over TLS (rustls, Mozilla roots).
  Release builds fetch only `https` URLs on `api.github.com`, `github.com` and
  `*.githubusercontent.com`, redirects included; the request carries no token
  and nothing but the version.
- Trust does not rest on GitHub: `update.json` must be signed with the
  maintainer's **Ed25519 key** (`verify_strict`), whose public key is compiled
  into the program (`TRUSTED_KEYS` in `rust/crates/codehop-core/src/update.rs`).
  The private key exists only as a secret of the release workflow's
  `release` environment and in an offline backup; a GitHub account or release
  page alone cannot produce an update the companion accepts. Manifests,
  signatures and release data are size-limited before they are parsed.
- The signed manifest names the version, size and SHA-256 of
  `codehop-companion.exe`. Only a **newer** version is installed (no
  downgrade, no pre-release for a stable install); the download is cut off as
  soon as it exceeds the signed size, deleted if its size or hash differs,
  and checked again right before it replaces the running program. A file
  that failed a check is never run.
- The new version must answer on the companion's port with its version
  within 30 seconds, or the previous version is put back and keeps running.
- No install while a code is waiting. A program in a folder the user cannot
  write is not updated. `"autoUpdate": false` in `config.json` turns the
  automatic check off.

*Residual risk:* whoever holds the signing key can ship an update to every
install that has automatic updates on. Malware running as your Windows user
can replace the program file directly, with or without this feature (see
threat 4).

### 9. Android app updates

*Threat:* the same as for the companion (threat 8), aimed at the APK from
GitHub, plus an F-Droid or self-built app being replaced by a different
build.

*Mitigations:*

- The updater exists only in the APK signed with the release key. At run
  time the app compares the SHA-256 of its signing certificate
  (`PackageManager.GET_SIGNING_CERTIFICATES`) with the release certificate
  and is not debuggable; the F-Droid recipe also builds without it
  (`-Pcodehop.updater=false`, which leaves out `REQUEST_INSTALL_PACKAGES`).
  F-Droid and debug builds therefore never look for or offer updates.
- Release builds ask only `https://api.github.com` (the latest **published**
  release; assets through the API, following GitHub's https redirects to its
  download host), without a token and with nothing but the version in the
  User-Agent. Only a build type that exists for the maintainer's emulator
  test (`-Pcodehop.updateTestApi`) can name another address.
- `update.json` must be signed with a key of `TRUSTED_KEYS` (Ed25519,
  `verify_strict`), its version must be newer and its Android `versionCode`
  higher than the installed one. The APK is streamed into the app's private
  cache, cut off as soon as it exceeds the signed size, and kept only if size
  and SHA-256 match; it is checked once more right before it is handed to the
  package installer. Partial and stale downloads are deleted.
- Installing takes the user's tap on the notification and Android's own
  confirmation. Android installs the update only if it is signed with the
  same certificate as the installed app and has a higher `versionCode`, so a
  file that somehow passed the manifest check but came from someone else
  cannot replace the app.

*Residual risk:* whoever holds both the update signing key and the APK
release key can ship an update, which the user still has to confirm.

## What is out of scope

- Compromise of your Windows account, phone or mail account
- SIM swap and SS7 interception. If an attacker receives your SMS, they do
  not need this tool.
- Social engineering that convinces you to read a code aloud or click through
  the phishing warning
- Denial of service on your own LAN

## Hardening checklist

- [ ] Prefer direct sign-in over app passwords where you can; read-only
      OAuth access is revocable per app.
- [ ] Use `"host": "127.0.0.1"` if you use the companion only for the Chrome
      extension.
- [ ] Use Tailscale instead of port forwarding. Never expose port 47823 to
      the internet.
- [ ] Set `smsHmacSecret` if you use a third-party SMS forwarder.
- [ ] Use a dedicated Gmail app password and revoke it when you stop using
      the tool.
- [ ] Keep auto-submit enabled only if you understand the origin check, and
      turn it off per site with **Don't auto-submit on this site** where you
      prefer to press the button yourself.
- [ ] Run `codehop-companion doctor` after changes; it checks the setup
      without changing anything, and shows whether updates arrive.
- [ ] Keep automatic updates on unless you update by hand
      (`codehop-companion update`); fixes reach you only through them.
- [ ] On Android, install the APK from GitHub (or F-Droid) and keep
      **Check for updates automatically** on, or update by other means
      (Obtainium, F-Droid); confirm an update only from the **Codehop X.Y.Z
      is ready** notification or **Advanced > Updates**.
