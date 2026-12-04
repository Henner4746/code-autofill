# Privacy Policy

Codehop (formerly Code Autofill) consists of an Android app, a Chrome extension and an optional companion for Windows. This policy covers all three. Effective date: 2026-12-04.

## Summary

- Codehop has no server. There is no Codehop account, no analytics, no advertising and no tracking.
- Mail is read directly from Google or Microsoft with read-only access, on your device, and only to find one-time codes.
- Codes are kept in memory for at most 10 minutes and are never written to disk or sent to anyone.

## What Codehop accesses

| Source | Permission | What is read | Why |
|---|---|---|---|
| Gmail | `https://www.googleapis.com/auth/gmail.readonly` | Sender, subject, date, authentication headers and text of messages received in the last 10 minutes (inbox and spam) | To find a one-time code and check that the sender is genuine |
| Outlook.com | Microsoft Graph `Mail.Read` | The same fields for messages in the inbox and junk folder | Same as above |
| Your Google or Microsoft profile | `openid`, `email` | Your email address | To show which account is signed in |
| SMS (Android) | `RECEIVE_SMS` | Incoming text messages | To find a one-time code; the text is discarded right after |

Codehop never sends, modifies, moves, labels, marks as read or deletes mail.

## Where data goes

- **Nowhere outside your devices.** Mail content and codes are processed on the device that fetched them.
- **Optional companion:** if you pair the Android app with the companion on your own PC, SMS that contain a code are sent to that PC over your local network or your own Tailscale network. Nothing is sent to the developer or to third parties.
- **Sign-in tokens** are stored encrypted: on Android with a key held in the Android Keystore, in the extension in the browser's extension storage, and in the companion with Windows DPAPI.

## Retention

- Codes: in memory only, deleted after 10 minutes or when used.
- Mail content: not stored; it is discarded right after a code is looked for.
- Sign-in tokens: until you sign out, uninstall, or revoke access in your Google or Microsoft account.

## Google API Services User Data Policy

Codehop's use and transfer of information received from Google APIs adheres to the [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy), including the Limited Use requirements. Data from Gmail is used only to show one-time codes to you, is not transferred to anyone, is not used for advertising, and is not read by humans.

## Revoking access

- Google: <https://myaccount.google.com/permissions>
- Microsoft: <https://account.live.com/consent/Manage>
- Or sign out in the app or the extension, which deletes the stored tokens.

## Contact

Questions or concerns: open an issue at <https://github.com/Henner4746/code-autofill/issues> or, for security matters, use the private advisory form described in [SECURITY.md](SECURITY.md).

---

## Datenschutzerklärung (Kurzfassung auf Deutsch)

Codehop hat keinen eigenen Server, kein Konto, keine Analyse und keine Werbung. Mails werden nur lesend und direkt bei Google oder Microsoft abgerufen, ausschließlich auf deinem Gerät und nur, um Einmal-Codes zu finden. Codes liegen höchstens 10 Minuten im Arbeitsspeicher und werden nie gespeichert oder weitergegeben. SMS gehen nur dann an deinen eigenen PC, wenn du die App mit dem PC-Dienst koppelst. Zugriff widerrufen: in deinem Google- oder Microsoft-Konto (Links oben) oder per Abmelden in App und Erweiterung.
