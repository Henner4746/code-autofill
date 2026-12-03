<div align="center">

<a href="README.md">English</a> · <a href="README.de.md">Deutsch</a>

<br><br>

<img src="assets/logo.svg" alt="Code Autofill Logo" width="104" height="104">

# Code Autofill

### Nie wieder 2FA-Codes abtippen.

**Einmal-Codes aus SMS, Gmail und Outlook landen in dem Moment im richtigen Login-Formular, in dem sie ankommen.**<br>
Läuft auf deinem eigenen PC · keine Cloud, kein Konto · Codes landen nie auf der Festplatte.

[![Node.js >= 22](https://img.shields.io/badge/node-%3E%3D22-339933?logo=nodedotjs&logoColor=white)](companion/package.json)
[![Chrome MV3](https://img.shields.io/badge/Chrome-MV3-4285F4?logo=googlechrome&logoColor=white)](extension/manifest.json)
[![Android 11+](https://img.shields.io/badge/Android-11%2B-3DDC84?logo=android&logoColor=white)](docs/setup-android.md)
[![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?logo=windows&logoColor=white)](#-schnellstart)
[![Lizenz: MIT](https://img.shields.io/badge/Lizenz-MIT-blue)](LICENSE)
[![100 % lokal](https://img.shields.io/badge/100%25-lokal-success)](#sicherheitsmodell)

[Schnellstart](#-schnellstart) · [So funktioniert's](#-so-funktionierts) · [Sicherheitsmodell](#sicherheitsmodell) · [Häufige Fragen](#-häufige-fragen)

<br>

<img src="assets/demo.png" alt="Eine Contoso-Login-Seite fragt nach einem Code. Die Vorschlagsleiste bietet den passenden Contoso-Code an und verdeckt einen Fabrikam-Code mit Phishing-Warnung; kurz darauf ist der Code eingefügt und bestätigt." width="820">

<sub>Der SMS-Code von <b>Contoso</b> wird auf <code>login.contoso.com</code> eingefügt und abgeschickt. Der <b>Fabrikam</b>-Code bleibt verdeckt: falsche Seite.</sub>

</div>

---

## Warum

Zwei-Faktor-Codes schützen Konten, aber das Abtippen nervt: Handy nehmen, entsperren, sechs Ziffern merken, zurückwechseln, eintippen, Enter. Bei Codes per Mail kommt noch das Postfach dazu. Chromes eingebautes SMS-Autofill funktioniert nur auf Seiten, die das WebOTP-Format nutzen. Passwortmanager lesen deine Mails überhaupt nicht.

**Code Autofill** ist ein kleiner Dienst auf deinem eigenen PC. Er erkennt Codes, sobald sie per SMS, Gmail oder Outlook.com eintreffen. Gehört der Code zur Seite, auf der du gerade bist, füllt die Chrome-Erweiterung ihn ein und schickt das Formular ab. Auf dem Handy erscheint der Code in der Vorschlagsleiste der Tastatur. Codes liegen nur im Arbeitsspeicher und sind nach 10 Minuten weg.

## ✨ Funktionen

<table>
<tr>
<td width="33%" valign="top">

**📥 Drei Quellen**<br>
SMS vom Android-Handy, Gmail per IMAP IDLE (Push) und Outlook.com / Hotmail über Microsoft Graph. Auch der Spam-Ordner wird geprüft.

</td>
<td width="33%" valign="top">

**⚡ Sofort eingefügt**<br>
Codes kommen per WebSocket an und werden eingefügt. Den passenden Bestätigen-Knopf drückt die Erweiterung gleich mit. Klappt auch mit Einzelziffer-Kästchen, Shadow DOM und React-, Vue- oder Angular-Feldern.

</td>
<td width="33%" valign="top">

**⌨️ Tastaturleiste**<br>
In Chrome eine Vorschlagsleiste im Stil einer Handytastatur. Auf Android erscheinen frische Codes in der Gboard-Vorschlagsleiste, optional auch als Inline-Vorschlag über den Autofill-Dienst.

</td>
</tr>
<tr>
<td valign="top">

**🛡️ An die Herkunft gebunden**<br>
Automatisch eingefügt wird nur, wenn der Code vom selben Dienst stammt wie die Seite im Tab. Gehört ein Code zu einem anderen Dienst, wird er mit Warnung verdeckt angezeigt.

</td>
<td valign="top">

**✉️ Echte Absender**<br>
Bei Mails wird DMARC/DKIM im obersten `Authentication-Results`-Header geprüft. Eine gefälschte „Von:“-Zeile löst nichts automatisch aus.

</td>
<td valign="top">

**🏦 Vorsicht bei Geld**<br>
Codes von Banken, Zahlungsdiensten und Krypto-Börsen werden nie automatisch abgeschickt. Das gilt auch für jede Nachricht, in der von TAN oder Zahlung die Rede ist.

</td>
</tr>
<tr>
<td valign="top">

**🧠 Schlaue Erkennung**<br>
Versteht das WebOTP-Format `@domain #code` und Code-Schlüsselwörter in vielen Sprachen. Beträge, Datumsangaben, Telefon- und Bestellnummern werden ausgefiltert.

</td>
<td valign="top">

**🔐 Nichts auf der Platte**<br>
Codes bleiben 10 Minuten im Arbeitsspeicher. Zugangsdaten sind mit Windows DPAPI verschlüsselt. Im Protokoll taucht nie ein Code auf.

</td>
<td valign="top">

**🌍 Auch unterwegs**<br>
Das Handy erreicht den PC im Heim-WLAN oder von überall über Tailscale. Ohne Portfreigabe und ohne fremden Relay-Server.

</td>
</tr>
</table>

<div align="center">
  <img src="assets/keyboard-strip.png" alt="Android-Handy: Ein Gmail-Code erscheint als Benachrichtigung und als zwei Chips in der Vorschlagsleiste der Tastatur, einer vom Autofill-Dienst und einer aus der Zwischenablage" width="720">
</div>

## 🧭 So funktioniert's

<div align="center">
  <img src="assets/architecture.svg" alt="Architektur: SMS (über die Android-App), Gmail (IMAP IDLE) und Outlook.com (Microsoft Graph) beliefern den Companion auf deinem PC. Er erkennt den Code, prüft den Absender, ordnet Login-Domains zu, wendet die Regeln an und hält den Code 10 Minuten im Arbeitsspeicher. Per Loopback-WebSocket gehen Codes an die Chrome-Erweiterung, per Long-Poll an die Android-App." width="900">
</div>

1. **Empfangen.** Die Android-App leitet eingehende SMS an den Companion weiter. Gmail meldet neue Mails per IMAP IDLE. Outlook wird alle 20 s abgefragt.
2. **Erkennen.** Der Companion findet den Code und ermittelt den Dienst dahinter: über den SMS-Absender, die geprüfte Mail-Domain oder die WebOTP-Herkunft. Die [Dienste-Tabelle](docs/services.md) ordnet jedem Dienst seine Login-Domains zu.
3. **Entscheiden.** Passt der Dienst zur Seite im Tab, wird der Code eingefügt und abgeschickt. Sonst erscheint er nur als Vorschlag.
4. **Beschleunigen.** Sobald du in Chrome ein Code-Feld anklickst, schickt die Erweiterung einen *Nudge*. Outlook wird dann zwei Minuten lang alle 3 s abgefragt, Gmail sofort geprüft.

Die komplette Pipeline, die Bewertungsregeln und die Entscheidungstabelle fürs automatische Absenden stehen in **[docs/how-it-works.md](docs/how-it-works.md)** (Englisch).

## 🚀 Schnellstart

**Voraussetzungen:** Windows 10/11, [Node.js 22+](https://nodejs.org), Chrome 116+ und optional ein Android-Handy ab Version 11.

### 1 · Companion installieren

```powershell
cd companion
npm install
npm run setup          # Tokens, Gmail, Outlook, Handy: jeder Schritt lässt sich überspringen
npm start              # im Vordergrund starten
npm run autostart      # oder: unsichtbar bei jeder Windows-Anmeldung starten, nach Absturz neu
```

Einzelne Teile richtest du später mit `npm run setup -- gmail`, `-- outlook`, `-- phone` oder `-- tokens` ein. Die Konfiguration liegt in `%USERPROFILE%\.code-autofill\config.json`. Den Autostart entfernst du mit `npm run autostart -- -Remove`.

### 2 · Chrome-Erweiterung laden

1. `chrome://extensions` öffnen und den **Entwicklermodus** einschalten.
2. **Entpackte Erweiterung laden** und den Ordner `extension/` wählen.
3. In den **Optionen** der Erweiterung den Erweiterungs-Token eintragen (Ausgabe von `npm run setup -- tokens`). Port `47823` bleibt so.

### 3 · Android-App installieren

Die APK von der [Releases](../../releases)-Seite installieren oder `android/` in Android Studio bauen. SMS-Zugriff erlauben. Mit dem optionalen Autofill-Dienst gibt es zusätzlich Inline-Vorschläge in der Tastatur.

### 4 · Handy koppeln

```powershell
npm run setup -- phone
```

Ist das Handy per USB mit `adb` verbunden, koppelt der Assistent es selbst über einen Deep Link `codeautofill://pair?url=…&token=…`. Sonst zeigt er Server-Adresse und Handy-Token zum Eintragen in der App. Damit das Handy den PC erreicht, braucht Windows eine Firewall-Freigabe, nur für **private** Netzwerke (PowerShell als Administrator):

```powershell
New-NetFirewallRule -DisplayName "Code Autofill" -Direction Inbound -Protocol TCP -LocalPort 47823 -Profile Private -Action Allow
```

Fertig. Öffne eine beliebige Login-Seite, die nach einem Code fragt, und sieh zu, wie er sich selbst einträgt.

## 🔌 Quellen einrichten

| Quelle | Was du brauchst | Anleitung |
|---|---|---|
| ✉️ **Gmail** | Bestätigung in zwei Schritten aktiv, ein 16-stelliges [App-Passwort](https://myaccount.google.com/apppasswords) und *In IMAP anzeigen* für **Alle Nachrichten** und **Spam**. Der Zugriff ist rein lesend, nichts wird als gelesen markiert. | [docs/setup-gmail.md](docs/setup-gmail.md) |
| ✉️ **Outlook.com / Hotmail** | Eine kostenlose App-Registrierung in [Microsoft Entra](https://entra.microsoft.com): *nur persönliche Microsoft-Konten*, öffentliche Clientflows an, delegiert `Mail.Read` + `offline_access`. Einmalige Anmeldung per Gerätecode. | [docs/setup-outlook.md](docs/setup-outlook.md) |
| 📱 **Android-Handy** | Android 11+, die Code-Autofill-App und die Kopplung per `npm run setup -- phone`. Läuft im WLAN oder über Tailscale. Auch fremde SMS-Weiterleitungs-Apps können an `/api/sms` senden, auf Wunsch mit HMAC-Signatur. | [docs/setup-android.md](docs/setup-android.md) |

<a id="sicherheitsmodell"></a>

## 🛡️ Sicherheitsmodell

Ein Autofill für 2FA-Codes darf kein Werkzeug zum Abfischen von 2FA-Codes werden. Diese Regeln setzt der Code durch:

- **Herkunftsbindung.** Automatisch eingefügt und abgeschickt wird nur, wenn die Login-Domains des Dienstes die *registrierbare Domain des Tabs* enthalten, also der Seite oben in der Adressleiste. Ein eingebettetes iframe kann keine andere Herkunft vortäuschen. Automatisch eingefügt werden nur Codes, die jünger als 5 Minuten sind.
- **Phishing-Warnung.** Gehört ein Code erkennbar zu einem anderen Dienst als die aktuelle Seite, wird er verdeckt und mit Warnung angezeigt. Zum Einfügen braucht es zwei bewusste Klicks.
- **Geprüfte Absender.** Mail-Codes werden nur abgeschickt, wenn der oberste `Authentication-Results`-Header DMARC-pass oder passendes DKIM-pass zeigt. Diesen Header hat dein eigener Mailanbieter gesetzt. Absender von Freemailern wie `@gmail.com` werden nie einer Webseite zugeordnet.
- **Spam heißt nur Vorschlag.** Codes aus dem Spam-Ordner werden nie automatisch abgeschickt.
- **Geld bleibt Handarbeit.** Codes von Banken, Zahlungsdiensten und Krypto-Börsen sowie Nachrichten, die von TAN, Zahlung oder Überweisung sprechen, werden nur angeboten.
- **Kein Raten.** Teilen sich zwei Dienste einen SMS-Absendernamen, wird dieser Name ignoriert. Nummern und Kurzwahlen verraten keinen Dienst.
- **Nichts wird gespeichert.** Codes leben nur im RAM und verfallen nach 10 Minuten. Im Protokoll steht `******` statt des Codes.
- **Verschlüsselte Zugangsdaten.** Gmail-App-Passwort und Microsoft-Anmeldung sind mit Windows DPAPI geschützt. Nur dein Windows-Benutzerkonto kann sie entschlüsseln.
- **Getrennte Tokens.** Zwei Zufalls-Tokens, verglichen in konstanter Zeit. Der Erweiterungs-Token gilt nur vom eigenen PC (Loopback) aus und nie von einer Webseite. Geräte im LAN brauchen den Handy-Token, der nur für die Handy-Endpunkte gilt.
- **Optional HMAC.** Mit `smsHmacSecret` müssen SMS-Zustellungen eine Signatur `X-Signature: hex(HMAC-SHA256(body))` mitschicken.

Schwachstelle gefunden? Bitte vertraulich melden, wie in [SECURITY.md](SECURITY.md) beschrieben.

## 🌐 Unterstützte Dienste

**78 Dienste sind eingebaut**, darunter Microsoft, Google, Apple, Amazon, GitHub, Discord, Steam, PayPal, OpenAI, Anthropic, Cloudflare und viele deutsche Anbieter wie Sparkasse, Deutsche Bahn, ELSTER, DHL und GMX. Jeder Eintrag ordnet SMS-Absender und Mail-Domains allen Domains zu, auf denen der Code gilt. Ein Microsoft-Code wird zum Beispiel auf `live.com`, `microsoftonline.com`, `office.com` und weiteren Domains akzeptiert.

Auch Codes von Absendern, die nicht in der Tabelle stehen, funktionieren. Bei geprüften Mails gilt die Absenderdomain selbst als Login-Domain. Alles andere erscheint in der Vorschlagsleiste.

Eigene Dienste kommen in `companion/services.local.json` (gleiches Format wie die eingebaute Tabelle). Die vollständige Liste steht in **[docs/services.md](docs/services.md)**.

## ❓ Häufige Fragen

<details>
<summary><b>Warum nicht einfach Chromes eingebautes Code-Autofill?</b></summary>

Chromes WebOTP füllt SMS-Codes nur auf Seiten aus, die das herkunftsgebundene Format `@domain #code` verwenden. Am Desktop braucht es dafür außerdem ein synchronisiertes Android-Handy mit Chrome. Mails liest Chrome nie. Code Autofill versteht dieses Format ebenfalls und erkennt zusätzlich die viel häufigeren Codes im Fließtext. Es deckt Gmail und Outlook ab, funktioniert auf jeder Seite mit Code-Feld und zeigt den Code auch auf der Handytastatur an.
</details>

<details>
<summary><b>Was ist mit Android 17, das OTP-SMS zurückhält?</b></summary>

Android 17 hält SMS mit Einmal-Codes bis zu drei Stunden vor SMS-lesenden Apps zurück. Bei normalen Code-SMS gilt das nur für Apps mit targetSdk 37; die Code-Autofill-App zielt bewusst auf API 36, diese SMS kommen also weiter sofort an. SMS im WebOTP-Format (`@domain #code`) werden auf jedem Android-17-Gerät zurückgehalten. Gmail- und Outlook-Codes sind nicht betroffen. Details in [docs/setup-android.md](docs/setup-android.md#android-17-otp-sms-hold).
</details>

<details>
<summary><b>Geht das auch mit dem iPhone?</b></summary>

Eine iOS-App gibt es nicht, denn iOS lässt Apps keine SMS lesen. Gmail, Outlook und die Chrome-Erweiterung funktionieren aber ganz ohne Handy. Grundsätzlich kann alles den Companion beliefern, was eine Nachricht mit Handy-Token an `/api/sms` schicken kann. Auf iOS wäre das zum Beispiel eine Kurzbefehle-Automation. Das ist ungetestet.
</details>

<details>
<summary><b>Werden meine Daten irgendwohin geschickt?</b></summary>

Nein. Der Companion verbindet sich nur mit den Mailanbietern, die du einrichtest (`imap.gmail.com`, Microsoft Graph und Anmeldung). Das Handy spricht direkt mit deinem PC. Es gibt keine Telemetrie, keine Statistik und keinen Relay-Server. Codes werden nie auf die Festplatte geschrieben.
</details>

<details>
<summary><b>Brauche ich überhaupt ein Handy?</b></summary>

Nein. Nur Mail (Gmail und/oder Outlook) plus Chrome-Erweiterung ist ein vollwertiges Setup. Das Handy kannst du später für SMS-Codes und Tastaturvorschläge dazunehmen.
</details>

<details>
<summary><b>Schickt es jemals eine Bank-TAN für mich ab?</b></summary>

Nein. Banken, Zahlungsdienste und Krypto-Börsen sind als „nie automatisch“ markiert. Jede Nachricht, die von TAN, Zahlung oder Überweisung spricht, landet nur in der Vorschlagsleiste. Geldbewegungen bestätigst du immer selbst.
</details>

## 🗺️ Roadmap

- [x] Quellen SMS, Gmail (IMAP IDLE) und Outlook.com (Graph)
- [x] Chrome-MV3-Erweiterung mit Autofill, automatischem Absenden und Vorschlagsleiste
- [x] Herkunftsbindung, DMARC/DKIM-Prüfung, Schutz für Finanzdienste und TANs
- [x] DPAPI-verschlüsselte Zugangsdaten und Autostart unter Windows
- [ ] Android-App als Release (APK auf GitHub Releases)
- [x] Android-App auf Englisch und Deutsch
- [ ] Englische Oberfläche für Einrichtungsassistent und Chrome-Erweiterung (i18n)
- [ ] Kopplung per QR-Code statt `adb` oder Abtippen
- [ ] Beliebige IMAP-Anbieter (GMX, WEB.DE, Yahoo, Proton Bridge, …)
- [ ] Microsoft-365-Geschäfts- und Schulkonten
- [ ] Companion für macOS und Linux (Schlüsselbund / libsecret statt DPAPI)
- [ ] Versionen für Firefox und Edge
- [ ] Eintrag im Chrome Web Store

## 📁 Projektstruktur

```
code-autofill/
├── companion/   Node.js-Dienst: Quellen, Erkennung, Zuordnung, HTTP- und WebSocket-API
├── extension/   Chrome-MV3-Erweiterung: Felderkennung, Einfügen, Vorschlagsleiste
├── android/     Kotlin-App: SMS-Weiterleitung, Tastaturvorschläge, Autofill-Dienst
├── docs/        Einrichtungsanleitungen, Funktionsweise, API-Referenz, Dienste-Liste (Englisch)
└── assets/      Logo, Screenshots und Diagramm (HTML-Quellen + Render-Skript in assets/src)
```

## 🤝 Mitmachen

Beiträge sind willkommen. Am meisten helfen neue Einträge für die Dienste-Tabelle und Testfälle für die Code-Erkennung. Bitte vorher [CONTRIBUTING.md](CONTRIBUTING.md) lesen und vor jedem Pull Request die Tests laufen lassen:

```powershell
cd companion
npm test
```

Bitte nie echte Codes, Telefonnummern, Mailadressen oder Tokens in Issues, Tests oder Screenshots posten.

## 📄 Lizenz

[MIT](LICENSE). Code Autofill ist ein unabhängiges Projekt und steht in keiner Verbindung zu Google, Microsoft oder den oben genannten Diensten.
