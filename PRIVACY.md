# Privacy Policy

Codehop (formerly Code Autofill) consists of an Android app, a Chrome extension and an optional companion for Windows. This policy covers all three. Effective date: 2026-12-04.

The same text is published as [PRIVACY.md in the repository](https://github.com/Henner4746/code-autofill/blob/main/PRIVACY.md) and on the [project website](https://henner4746.github.io/code-autofill/privacy.html).

## Summary

Codehop has no server of its own: no Codehop account, no analytics, no advertising. The Android app reads incoming SMS, and the app and the Chrome extension read mail directly from Google or Microsoft with read-only access, only to find one-time codes. All processing happens on your device or, with the optional companion, on your own PC. Codes stay in memory for at most 10 minutes and are never written to disk or sent to anyone. Codehop's use and transfer of information received from Google APIs adheres to the [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy), including the Limited Use requirements.

## What Codehop accesses

| Source | Permission | What is read | Why |
|---|---|---|---|
| Gmail | `https://www.googleapis.com/auth/gmail.readonly` | Sender, subject, date, authentication headers and text of messages received in the last 10 minutes (inbox and spam) | To find a one-time code and check that the sender is genuine |
| Outlook.com | Microsoft Graph `Mail.Read` | The same fields for messages in the inbox and junk folder | Same as above |
| Outlook.com | `offline_access` | Nothing; it lets Microsoft issue a refresh token | To stay signed in without asking again |
| Your Google or Microsoft profile | `openid`, `email` | Your email address | To show which account is signed in |
| SMS (Android) | `RECEIVE_SMS` | Incoming text messages | To find a one-time code; the text is discarded right after |
| Gmail through the companion (optional) | IMAP with an app password you create | The same fields as for Gmail above | Same as above |

Codehop never sends, modifies, moves, labels, marks as read or deletes mail.

## Where data goes

- **Nowhere outside your devices.** Mail content and codes are processed on the device that fetched them. Codehop has no server, no analytics, no crash reporting and no advertising.
- **Optional companion:** if you pair the Android app with the companion on your own PC, SMS that contain a code are sent to that PC over your local network or your own Tailscale network. The companion discards the SMS text right after it has looked for the code. Your paired devices also tell each other when a code has been used, by its random ID only, so it is greyed out everywhere. Nothing is sent to the developer or to third parties.
- **Update check of the companion:** a few minutes after it starts and then about once a day, the companion asks GitHub for the latest Codehop release (`api.github.com`) and, when there is a newer one, downloads it from GitHub (`github.com`, which hands the file out from `objects.githubusercontent.com` or `release-assets.githubusercontent.com`). These requests carry no personal data, no token and nothing from your mail or SMS; the only thing they say about your installation is the companion's version, in the User-Agent (`codehop-companion/2.0.0`). GitHub sees your IP address, as with any download, under [GitHub's privacy statement](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement). To turn the automatic check off, add `"autoUpdate": false` to the companion's `config.json`; `codehop-companion update` then checks only when you run it.
- **Update check of the Android app (only the APK from GitHub):** the app installed from a GitHub release, signed with the project's release key, asks GitHub for the latest Codehop release (`api.github.com`) about an hour after it was installed or updated and then about once a day, preferably over Wi-Fi. When there is a newer one, it downloads the APK through GitHub's API, which hands the file out from `objects.githubusercontent.com` or `release-assets.githubusercontent.com`, and installs it only when you tap the notification and confirm Android's prompt. These requests carry no personal data, no token and nothing from your mail or SMS; the only thing they say about your installation is the app's version, in the User-Agent (`codehop-android/2.0.0`). GitHub sees your IP address, as with any download, under the same privacy statement. To turn the automatic check off, switch off **Check for updates automatically** under **Advanced** in the app; **Check for updates** there then checks only when you tap it. The app from F-Droid and builds you make yourself have no update check.
- **Sign-in tokens** stay on the device that uses them. On Android they are encrypted with a key held in the Android Keystore, and in the companion with Windows DPAPI. The extension keeps access tokens in memory (`chrome.storage.session`) and the Microsoft refresh token in its local extension storage in your browser profile (`chrome.storage.local`).

## Retention

- Codes: in memory only (RAM), deleted after 10 minutes or when used. A code copied on the phone is removed from the clipboard when it expires.
- Mail content and SMS text: not stored; they are discarded right after a code is looked for.
- Sites where you turned off automatic submit in the extension: their domain names, in the extension's local storage, until you remove them in the options or uninstall the extension.
- Sign-in tokens: until you sign out, uninstall, or revoke access in your Google or Microsoft account.

## Google API Services User Data Policy

Codehop's use and transfer of information received from Google APIs adheres to the [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy), including the Limited Use requirements. Data from Gmail is used only to show one-time codes to you, is not transferred to anyone, is not used for advertising, and is not read by humans.

## Chrome Web Store data-use disclosure

This section applies to the Chrome extension, including when it is listed in the Chrome Web Store.

- **Data the extension handles:** personal communications (mail, read on your computer only to find a one-time code), personally identifiable information (the email address of the signed-in account), authentication information (sign-in tokens, and the optional companion token), and website content (the current page is checked for a code field and its site is compared with the code's service; if you choose **Don't auto-submit on this site**, that site's domain name is saved in the extension's settings).
- **Data is not sold** to third parties, outside of the approved use cases.
- **Data is not used or transferred** for purposes that are unrelated to the extension's single purpose of filling in one-time codes.
- **Data is not used or transferred** to determine creditworthiness or for lending purposes.
- The use of information received from Google APIs adheres to the [Chrome Web Store User Data Policy](https://developer.chrome.com/docs/webstore/program-policies/user-data-faq), including the Limited Use requirements.

## Revoking access

- Google: <https://myaccount.google.com/permissions>
- Microsoft: <https://account.live.com/consent/Manage>
- Or sign out in the app or the extension, which deletes the stored tokens.

## Contact

Questions or concerns: open an issue at <https://github.com/Henner4746/code-autofill/issues>. For security or privacy matters that should not be public, report them privately through GitHub security advisories at <https://github.com/Henner4746/code-autofill/security/advisories/new>, as described in [SECURITY.md](https://github.com/Henner4746/code-autofill/blob/main/SECURITY.md).

---

## Datenschutzerklärung (deutsch)

**Kurzfassung.** Codehop hat keinen eigenen Server: kein Codehop-Konto, keine Analyse, keine Werbung. Die Android-App liest eingehende SMS, und App und Chrome-Erweiterung lesen Mails direkt bei Google oder Microsoft, nur lesend und nur, um Einmal-Codes zu finden. Die Verarbeitung findet ausschließlich auf deinem Gerät statt oder, mit dem optionalen Companion, auf deinem eigenen PC. Codes liegen höchstens 10 Minuten im Arbeitsspeicher und werden nie auf die Festplatte geschrieben oder an jemanden gesendet. Die Nutzung und Weitergabe von Informationen, die Codehop über Google-APIs erhält, entspricht der [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy), einschließlich der Anforderungen zur eingeschränkten Nutzung (Limited Use).

**Berechtigungen.** Gmail: `https://www.googleapis.com/auth/gmail.readonly`. Outlook.com: Microsoft Graph `Mail.Read` und `offline_access` (Refresh-Token, damit die Anmeldung bestehen bleibt). Bei beiden: `openid` und `email`, um das angemeldete Konto anzuzeigen. Android: `RECEIVE_SMS`. Gelesen werden Absender, Betreff, Datum, Authentifizierungs-Header und Text von Mails der letzten 10 Minuten (Posteingang und Spam beziehungsweise Junk-E-Mail). Codehop sendet, ändert, verschiebt, markiert oder löscht keine Mails.

**Wohin Daten gehen.** Nirgendwohin außerhalb deiner Geräte. SMS mit Code gehen nur dann an deinen eigenen PC, wenn du die App mit dem Companion koppelst, und zwar über dein lokales Netz oder dein eigenes Tailscale-Netz; der Companion verwirft den SMS-Text direkt nach der Code-Suche. Gekoppelte Geräte melden sich gegenseitig, wenn ein Code benutzt wurde, nur mit dessen zufälliger ID. Der Companion fragt einige Minuten nach dem Start und danach etwa einmal am Tag bei GitHub nach der neuesten Codehop-Version (`api.github.com`) und lädt eine neuere von GitHub (`github.com`, ausgeliefert über `objects.githubusercontent.com` oder `release-assets.githubusercontent.com`); diese Anfragen enthalten keine persönlichen Daten, kein Token und nichts aus Mails oder SMS, nur die Version des Companions im User-Agent. GitHub sieht dabei wie bei jedem Download deine IP-Adresse. Abschalten: `"autoUpdate": false` in die `config.json` des Companions eintragen; `codehop-companion update` prüft dann nur, wenn du es aufrufst. Die Android-App aus einem GitHub-Release (signiert mit dem Release-Schlüssel des Projekts) fragt etwa eine Stunde nach der Installation oder einem Update und danach etwa einmal am Tag, bevorzugt über WLAN, bei GitHub nach der neuesten Version (`api.github.com`), lädt eine neuere APK über GitHubs API (ausgeliefert über `objects.githubusercontent.com` oder `release-assets.githubusercontent.com`) und installiert sie erst, wenn du auf die Benachrichtigung tippst und Androids Rückfrage bestätigst; auch diese Anfragen enthalten nur die Version der App im User-Agent. Abschalten: in der App unter **Erweitert** den Schalter **Automatisch nach Updates suchen**; **Nach Updates suchen** prüft dann nur auf Tippen. Die App aus F-Droid und selbst gebaute Versionen suchen nicht nach Updates. Anmelde-Tokens bleiben auf dem Gerät, das sie nutzt: auf Android verschlüsselt mit einem Schlüssel aus dem Android Keystore, im Companion mit Windows DPAPI; die Erweiterung hält Zugriffstokens im Arbeitsspeicher (`chrome.storage.session`) und den Microsoft-Refresh-Token im lokalen Erweiterungsspeicher deines Browserprofils (`chrome.storage.local`).

**Speicherdauer.** Codes: nur im Arbeitsspeicher, höchstens 10 Minuten; ein auf dem Handy kopierter Code wird bei Ablauf aus der Zwischenablage gelöscht. Mail-Inhalte und SMS-Texte: werden nicht gespeichert. Seiten, auf denen du in der Erweiterung das automatische Absenden ausgeschaltet hast: deren Domainnamen im lokalen Speicher der Erweiterung, bis du sie in den Optionen entfernst oder die Erweiterung deinstallierst. Anmelde-Tokens: bis zur Abmeldung, Deinstallation oder zum Widerruf im Google- oder Microsoft-Konto.

**Chrome Web Store.** Die Erweiterung verarbeitet Mails (nur lokal, zur Code-Suche), die E-Mail-Adresse des angemeldeten Kontos, Anmelde-Tokens und die aktuelle Webseite (nur um ein Code-Feld und dessen Website zu erkennen). Daten werden nicht verkauft, nicht für fremde Zwecke genutzt oder weitergegeben und nicht zur Bewertung der Kreditwürdigkeit verwendet. Die Nutzung von Informationen aus Google-APIs entspricht der Chrome Web Store User Data Policy, einschließlich der Limited-Use-Anforderungen.

**Widerruf und Kontakt.** Zugriff widerrufen: in deinem Google- oder Microsoft-Konto (Links oben) oder per Abmelden in App und Erweiterung. Fragen: als Issue im Repository; Sicherheits- und Datenschutzthemen, die nicht öffentlich sein sollen, vertraulich über die GitHub-Sicherheitsmeldungen (Security Advisories, Link oben).
