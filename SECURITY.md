# Security Policy

Code Autofill handles one-time codes, the second factor that protects your
accounts. Security is the product, not a feature. This document describes what
the design protects against, what it does not, and how to report a problem.

## Supported versions

| Version | Supported |
| ------- | --------- |
| 1.x     | Yes       |
| < 1.0   | No        |

Only the latest release receives fixes.

## Reporting a vulnerability

**Do not open a public issue for security problems.**

Report privately through GitHub Security Advisories: open the **Security** tab
of this repository and choose **Report a vulnerability**, or go directly to
<https://github.com/Henner4746/code-autofill/security/advisories/new>.

Please include:

- affected component (`companion`, `extension`, `android`) and version
- steps to reproduce, or a proof of concept
- impact: what an attacker gains and what they need beforehand

What to expect:

- acknowledgement within **7 days**
- an assessment and a fix plan within **30 days** for confirmed issues
- credit in the advisory and `CHANGELOG.md`, unless you prefer to stay anonymous

Never include real codes, tokens, app passwords or personal messages in a
report. Redacted samples are enough.

## Design summary

- Everything runs on your own devices. No cloud service, no telemetry.
- Codes live **only in RAM** and expire after **10 minutes**. They are never
  written to disk.
- Secrets (Gmail app password, Microsoft token cache) are encrypted with
  **Windows DPAPI**, bound to your Windows user.
- Gmail is opened **read-only** (IMAP `EXAMINE`); Outlook uses the
  `Mail.Read` scope only. Nothing is marked as read, moved or deleted.
- Auto-fill **and** auto-submit happen only when every check passes. Anything
  less becomes a suggestion that needs a click.

## Threat model

### 1. Phishing and adversary-in-the-middle (AiTM) pages

*Threat:* you are on `examp1e-login.com`, a proxy that relays your real login
to `example.com`. You request a code, and the tool fills it into the phishing
page.

*Mitigations:*

- Each code is bound to the service it came from: SMS sender ID, verified mail
  domain or WebOTP origin (`@example.com #123456`).
- Codes are filled and submitted only when the **top-level tab's registrable
  domain** belongs to that service. Frames cannot claim a different origin; a
  Microsoft login iframe inside a foreign page does not count as Microsoft.
- Codes for a different service than the current page are **masked** with a
  warning and need two deliberate clicks to reveal.
- Look-alike domains do not match: comparison uses the public suffix list
  (`tldts`), not substring matching.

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
  companion status.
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
Code Autofill does not make this situation worse in any meaningful way: such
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

- Received SMS are forwarded to your companion only, authenticated with the
  phone token.
- Copying a code to the clipboard makes it visible to the keyboard and to
  apps that can read the clipboard (restricted on Android 10+).
- Pairing data is passed via a local `adb` deep link, not over the network.

## What is out of scope

- Compromise of your Windows account, phone or mail account
- SIM swap and SS7 interception. If an attacker receives your SMS, they do
  not need this tool.
- Social engineering that convinces you to read a code aloud or click through
  the phishing warning
- Denial of service on your own LAN

## Hardening checklist

- [ ] Use `"host": "127.0.0.1"` if you only need the Chrome extension.
- [ ] Use Tailscale instead of port forwarding. Never expose port 47823 to
      the internet.
- [ ] Set `smsHmacSecret` if you use a third-party SMS forwarder.
- [ ] Use a dedicated Gmail app password and revoke it when you stop using
      the tool.
- [ ] Keep auto-submit enabled only if you understand the origin check.
