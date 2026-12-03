<div align="center">

<img src="assets/logo.svg" alt="Code Autofill Logo" width="96" height="96">

# Code Autofill

Selbst gehostetes Autofill für Einmal-Codes aus SMS, Gmail und Outlook, in Chrome und auf Android.

[![CI](https://img.shields.io/github/actions/workflow/status/Henner4746/code-autofill/ci.yml?branch=main&label=CI)](https://github.com/Henner4746/code-autofill/actions/workflows/ci.yml)
[![Neueste Version](https://img.shields.io/github/v/release/Henner4746/code-autofill?label=release)](https://github.com/Henner4746/code-autofill/releases/latest)
[![Lizenz](https://img.shields.io/github/license/Henner4746/code-autofill)](LICENSE)
[![Plattformen](https://img.shields.io/badge/platforms-Windows%20%7C%20Chrome%20%7C%20Android-informational)](#voraussetzungen)

[English](README.md) | Deutsch

<br>

<img src="assets/demo.png" alt="Eine Contoso-Login-Seite fragt nach einem Code. Die Vorschlagsleiste bietet den passenden Contoso-Code an und verdeckt einen Fabrikam-Code mit Phishing-Warnung. Kurz darauf ist der Code eingefügt und abgeschickt." width="820">

<sub>Der SMS-Code von Contoso wird auf <code>login.contoso.com</code> eingefügt und abgeschickt. Der Fabrikam-Code bleibt verdeckt, weil er zu einer anderen Seite gehört.</sub>

</div>

## Inhalt

- [Überblick](#überblick)
- [Funktionen](#funktionen)
- [Funktionsweise](#funktionsweise)
- [Voraussetzungen](#voraussetzungen)
- [Installation](#installation)
- [Konfiguration](#konfiguration)
- [Sicherheitsmodell](#sicherheitsmodell)
- [Unterstützte Dienste](#unterstützte-dienste)
- [Häufige Fragen](#häufige-fragen)
- [Roadmap](#roadmap)
- [Mitwirken](#mitwirken)
- [Lizenz](#lizenz)

## Überblick

Code Autofill nimmt Einmal-Codes aus SMS, Gmail und Outlook.com entgegen, sobald sie eintreffen, und bietet sie dort an, wo man sich anmeldet: in Chrome auf einem Windows-PC und auf Android in der Vorschlagsleiste der Tastatur. Gehört ein Code zur Seite im aktiven Tab, fügt die Erweiterung ihn ein und schickt das Formular ab.

Die gesamte Verarbeitung übernimmt ein Companion-Dienst auf dem eigenen PC. Es gibt keinen Cloud-Dienst und kein Konto. Der Companion hält Codes nur im Arbeitsspeicher und verwirft sie nach 10 Minuten.

Das in Chrome eingebaute SMS-Autofill funktioniert nur auf Seiten, die das WebOTP-Format verwenden, und Passwortmanager lesen keine Mails. Code Autofill deckt beides ab und bindet jeden Code an den Dienst, der ihn gesendet hat: Automatisch eingefügt wird ein Code nur auf den Login-Domains dieses Dienstes.

Das Projekt besteht aus drei Komponenten:

| Komponente | Pfad | Aufgabe |
|---|---|---|
| Companion | [`companion/`](companion) | Node.js-Dienst auf dem PC. Liest Mails, empfängt SMS vom Handy, erkennt und bewertet Codes und stellt sie über eine lokale HTTP- und WebSocket-API bereit. |
| Erweiterung | [`extension/`](extension) | Chrome-Erweiterung (Manifest V3). Erkennt Code-Felder, fügt Codes ein, schickt Formulare ab und zeigt die Vorschlagsleiste. |
| Android-App | [`android/`](android) | Kotlin-App. Leitet SMS an den Companion weiter, empfängt Mail-Codes und bietet Codes über die Zwischenablage und einen optionalen Autofill-Dienst an. |

## Funktionen

| Bereich | Details |
|---|---|
| Quellen | SMS vom Android-Handy, Gmail über IMAP IDLE, Outlook.com und Hotmail über Microsoft Graph. Spam-Ordner werden ebenfalls geprüft. |
| Einfügen | Codes erreichen die Erweiterung per WebSocket und werden sofort eingefügt. Unterstützt Einzelziffer-Felder, Shadow DOM sowie Eingabefelder in React, Vue und Angular. Ein passender Absenden-Knopf wird betätigt. |
| Vorschlagsleiste | In Chrome eine Vorschlagsleiste über dem Code-Feld. Auf Android erscheinen neue Codes in der Gboard-Vorschlagsleiste, optional auch als Inline-Vorschlag über den Autofill-Dienst. |
| Herkunftsbindung | Ein Code wird nur dann automatisch eingefügt, wenn er zum selben Dienst gehört wie die Seite im Tab. Codes anderer Dienste werden verdeckt und mit einer Warnung angezeigt. |
| Absenderprüfung | Mail-Codes gelten nur als vertrauenswürdig, wenn der oberste `Authentication-Results`-Header DMARC-pass oder passendes DKIM-pass zeigt. |
| Schutz bei Finanzdiensten | Codes von Banken, Zahlungsdiensten und Krypto-Börsen sowie Nachrichten, die eine TAN oder Zahlung erwähnen, werden nie automatisch abgeschickt. |
| Erkennung | Versteht das WebOTP-Format `@domain #code` und Code-Schlüsselwörter in vielen Sprachen. Beträge, Datumsangaben, Telefon- und Bestellnummern werden herausgefiltert. |
| Speicherung | Codes bleiben 10 Minuten im Arbeitsspeicher. Zugangsdaten sind mit Windows DPAPI verschlüsselt. Protokolle enthalten nie einen Code. |
| Netzwerk | Das Handy erreicht den PC im lokalen Netz oder über Tailscale. Ohne Portfreigabe und ohne fremden Relay-Server. |

<div align="center">
  <img src="assets/keyboard-strip.png" alt="Android-Handy: Ein Gmail-Code erscheint als Benachrichtigung und als zwei Einträge in der Vorschlagsleiste der Tastatur, einer vom Autofill-Dienst und einer aus der Zwischenablage." width="720">
</div>

## Funktionsweise

<div align="center">
  <img src="assets/architecture.svg" alt="Architektur: SMS (über die Android-App), Gmail (IMAP IDLE) und Outlook.com (Microsoft Graph) beliefern den Companion auf dem PC. Der Companion erkennt den Code, prüft den Absender, ordnet Login-Domains zu, wendet die Regeln an und hält den Code 10 Minuten im Arbeitsspeicher. Per Loopback-WebSocket gehen Codes an die Chrome-Erweiterung, per Long-Polling an die Android-App." width="900">
</div>

Die Android-App leitet eingehende SMS an den Companion weiter, Gmail meldet neue Mails über IMAP IDLE, und Outlook.com wird alle 20 Sekunden abgefragt. Der Companion erkennt den Code und ermittelt den absendenden Dienst über den SMS-Absendernamen, die geprüfte Mail-Domain oder die WebOTP-Herkunft. Die [Dienste-Tabelle](docs/services.md) ordnet jedem Dienst die Domains zu, auf denen seine Codes gelten. Passt dieser Dienst zur Seite im aktiven Tab, fügt die Erweiterung den Code ein und schickt das Formular ab; andernfalls wird der Code nur als Vorschlag angeboten. Erhält ein Code-Feld den Fokus, benachrichtigt die Erweiterung den Companion, der Outlook dann 2 Minuten lang alle 3 Sekunden abfragt und Gmail sofort prüft.

Die vollständige Pipeline, die Bewertungsregeln und die Entscheidungstabelle für das automatische Absenden beschreibt [docs/how-it-works.md](docs/how-it-works.md) (Englisch).

## Voraussetzungen

| Komponente | Voraussetzung |
|---|---|
| Companion | Windows 10 oder 11, [Node.js](https://nodejs.org) 22 oder neuer |
| Erweiterung | Google Chrome 116 oder neuer |
| Android-App | Android 11 (API-Level 30) oder neuer. Optional; nur für SMS-Codes und Tastaturvorschläge nötig. |
| Gmail-Quelle | Ein Google-Konto mit Bestätigung in zwei Schritten und einem App-Passwort |
| Outlook-Quelle | Ein persönliches Microsoft-Konto (Outlook.com, Hotmail) und eine kostenlose App-Registrierung in Microsoft Entra |

Eine Einrichtung nur mit Mail-Quellen und der Erweiterung, ohne Handy, wird vollständig unterstützt.

## Installation

Builds der Android-App und der Erweiterung liegen dem [neuesten Release](https://github.com/Henner4746/code-autofill/releases/latest) bei.

> [!NOTE]
> Der Einrichtungsassistent des Companion und die Oberfläche der Erweiterung sind derzeit auf Deutsch. Die Android-App ist auf Englisch und Deutsch verfügbar.

### 1. Companion

```powershell
git clone https://github.com/Henner4746/code-autofill.git
cd code-autofill\companion
npm install
npm run setup        # Tokens, Gmail, Outlook, Handy; jeder Schritt lässt sich überspringen
npm start            # im Vordergrund starten
```

Damit der Companion bei jeder Windows-Anmeldung unsichtbar startet und nach einem Absturz neu startet, `npm run autostart` ausführen. Entfernt wird die Aufgabe mit `npm run autostart -- -Remove`. Einzelne Teile lassen sich später mit `npm run setup -- gmail`, `-- outlook`, `-- phone` oder `-- tokens` einrichten.

Anleitungen für die Quellen: [Gmail](docs/setup-gmail.md), [Outlook.com](docs/setup-outlook.md) (Englisch).

### 2. Chrome-Erweiterung

Die Erweiterung ist noch nicht im Chrome Web Store gelistet und wird als entpackte Erweiterung geladen.

1. `code-autofill-chrome-extension-<version>.zip` aus dem [neuesten Release](https://github.com/Henner4746/code-autofill/releases/latest) herunterladen und entpacken oder den Ordner `extension/` aus dem Repository verwenden.
2. `chrome://extensions` öffnen und den **Entwicklermodus** einschalten.
3. **Entpackte Erweiterung laden** wählen und den entpackten Ordner auswählen.
4. In den Optionen der Erweiterung den Erweiterungs-Token eintragen, den `npm run setup -- tokens` ausgibt. Den Standardport `47823` beibehalten.

Details: [docs/setup-chrome.md](docs/setup-chrome.md) (Englisch).

### 3. Android-App

Die App lässt sich auf drei Wegen installieren:

- **GitHub Releases.** `code-autofill-<version>.apk` aus dem [neuesten Release](https://github.com/Henner4746/code-autofill/releases/latest) herunterladen und auf dem Handy öffnen.
- **Obtainium.** Die App in [Obtainium](https://github.com/ImranR98/Obtainium) mit der Repository-Adresse `https://github.com/Henner4746/code-autofill` hinzufügen, um Updates direkt aus GitHub Releases zu erhalten.
- **Aus dem Quellcode.** `android/` mit Android Studio oder `gradlew assembleDebug` bauen.

Die Berechtigungen für SMS und Benachrichtigungen erteilen, wenn die App danach fragt.

> [!NOTE]
> Ab Android 13 können Berechtigungen für nicht aus dem Play Store installierte Apps als eingeschränkte Einstellung gesperrt sein. Ab Android 15 betrifft das auch den SMS-Zugriff. Unter **Einstellungen > Apps > Code Autofill** das Menü oben rechts öffnen, **Eingeschränkte Einstellungen zulassen** wählen und die Berechtigung erneut erteilen.

Handy mit dem Companion koppeln:

```powershell
npm run setup -- phone
```

Ist das Handy per USB mit `adb` verbunden, koppelt der Assistent es automatisch. Andernfalls zeigt er Server-Adresse und Handy-Token zum Eintragen in der App an. Damit das Handy den PC erreicht, den Port für private Netzwerke freigeben (PowerShell als Administrator):

```powershell
New-NetFirewallRule -DisplayName "Code Autofill" -Direction Inbound -Protocol TCP -LocalPort 47823 -Profile Private -Action Allow
```

Details, auch zu Tailscale und dem optionalen Autofill-Dienst: [docs/setup-android.md](docs/setup-android.md) (Englisch).

## Konfiguration

Der Companion speichert seine Konfiguration in `%USERPROFILE%\.code-autofill\config.json`. Der Ordner lässt sich mit der Umgebungsvariablen `CODE_AUTOFILL_HOME` ändern. Verschlüsselte Zugangsdaten liegen im selben Ordner.

Die Dokumentation ist auf Englisch:

| Dokument | Inhalt |
|---|---|
| [docs/setup-gmail.md](docs/setup-gmail.md) | Gmail-App-Passwort, IMAP-Ordner, Fehlerbehebung |
| [docs/setup-outlook.md](docs/setup-outlook.md) | App-Registrierung in Microsoft Entra, Anmeldung per Gerätecode |
| [docs/setup-chrome.md](docs/setup-chrome.md) | Installation der Erweiterung, Token, Statusanzeige, Berechtigungen |
| [docs/setup-android.md](docs/setup-android.md) | App-Berechtigungen, Kopplung, Firewall, Tailscale, Autofill-Dienst |
| [docs/how-it-works.md](docs/how-it-works.md#configuration-reference) | Konfigurationsreferenz mit allen Schlüsseln und Standardwerten |
| [docs/api.md](docs/api.md) | HTTP- und WebSocket-API, SMS-Weiterleitungen von Drittanbietern, HMAC-Signaturen |
| [docs/services.md](docs/services.md) | Dienste-Tabelle und Ergänzungen über `services.local.json` |

## Sicherheitsmodell

Ein Autofill für Einmal-Codes darf nicht zum Werkzeug für deren Phishing werden. Companion und Erweiterung setzen diese Regeln durch:

- **Herkunftsbindung.** Ein Code wird nur dann automatisch eingefügt und abgeschickt, wenn die Login-Domains seines Dienstes die registrierbare Domain der Seite im Tab enthalten. Eingebettete Frames können keine andere Herkunft vortäuschen. Automatisch eingefügt werden nur Codes, die jünger als 5 Minuten sind.
- **Warnung bei Abweichung.** Ein Code, der zu einem anderen Dienst gehört als die aktuelle Seite, wird verdeckt angezeigt und erst nach zwei bewussten Klicks eingefügt.
- **Geprüfte Mail-Absender.** Mail-Codes werden nur bei DMARC-pass oder passendem DKIM-pass im obersten `Authentication-Results`-Header automatisch abgeschickt. Absenderdomains von Freemail-Anbietern werden nie einer Webseite zugeordnet.
- **Eingeschränkte Kategorien.** Codes aus dem Spam-Ordner, von Finanzdiensten und aus Nachrichten, die eine TAN, Zahlung oder Überweisung erwähnen, werden angeboten, aber nie automatisch abgeschickt.
- **Keine Speicherung.** Codes existieren nur im Arbeitsspeicher und verfallen nach 10 Minuten. Protokolle zeigen `******` anstelle des Codes.
- **Verschlüsselte Zugangsdaten.** Das Gmail-App-Passwort und die Microsoft-Tokens sind mit Windows DPAPI für das aktuelle Windows-Benutzerkonto verschlüsselt.
- **Getrennte Tokens.** Der Erweiterungs-Token wird nur über Loopback und nur von einer `chrome-extension://`-Herkunft akzeptiert. Geräte im Netzwerk brauchen einen eigenen Handy-Token, der nur für die Handy-Endpunkte gilt. Tokens werden in konstanter Zeit verglichen.
- **Optionales HMAC.** Ist `smsHmacSecret` gesetzt, muss jede SMS-Zustellung einen gültigen `X-Signature`-Header tragen.

Das Bedrohungsmodell und seine Grenzen beschreibt [docs/how-it-works.md](docs/how-it-works.md#security-model) (Englisch). Sicherheitslücken bitte wie in [SECURITY.md](SECURITY.md) beschrieben vertraulich melden, nicht über ein öffentliches Issue.

## Unterstützte Dienste

Die eingebaute Dienste-Tabelle umfasst 78 Dienste, darunter Microsoft, Google, Apple, Amazon, GitHub, Discord, Steam, PayPal, Cloudflare und viele deutsche Anbieter. Jeder Eintrag ordnet SMS-Absendernamen und Mail-Domains allen Domains zu, auf denen der Code gilt.

Codes von Absendern außerhalb der Tabelle funktionieren ebenfalls: Bei geprüften Mails gilt die Domain des Absenders als Login-Domain, alle anderen Codes erscheinen in der Vorschlagsleiste. Weitere Dienste lassen sich in `companion/services.local.json` festlegen.

Die vollständige Liste steht in [docs/services.md](docs/services.md).

## Häufige Fragen

<details>
<summary><b>Was unterscheidet das vom eingebauten Code-Autofill in Chrome?</b></summary>

Die WebOTP-Unterstützung in Chrome füllt SMS-Codes nur auf Seiten aus, die das Format `@domain #code` senden, und setzt am Desktop ein synchronisiertes Android-Handy mit Chrome voraus. Mails liest sie nicht. Code Autofill unterstützt dieses Format ebenso wie Codes im Fließtext, deckt Gmail und Outlook ab und funktioniert auf jeder Seite mit Code-Feld.
</details>

<details>
<summary><b>Brauche ich ein Android-Handy?</b></summary>

Nein. Mail-Quellen und die Chrome-Erweiterung funktionieren ohne Handy. Die Android-App ergänzt SMS-Codes und Tastaturvorschläge.
</details>

<details>
<summary><b>Funktioniert es mit einem iPhone?</b></summary>

Eine iOS-App gibt es nicht, da iOS Apps keinen Zugriff auf SMS erlaubt. Mail-Quellen und die Erweiterung funktionieren ohne Handy. Jeder Client, der mit dem Handy-Token eine Anfrage an `/api/sms` senden kann, kann Nachrichten an den Companion liefern; unter iOS ist das nicht getestet.
</details>

<details>
<summary><b>Werden Daten an Dritte gesendet?</b></summary>

Nein. Der Companion verbindet sich nur mit den eingerichteten Mailanbietern, und das Handy verbindet sich direkt mit dem eigenen PC. Es gibt keine Telemetrie, keine Statistik und keinen Relay-Server.
</details>

<details>
<summary><b>Verzögert Android 17 Code-SMS?</b></summary>

Android 17 hält SMS mit Einmal-Codes bis zu drei Stunden vor SMS-lesenden Apps zurück. Bei gewöhnlichen Code-SMS betrifft das nur Apps mit Ziel-API-Level 37. Die App zielt auf API-Level 36, diese Nachrichten kommen daher ohne Verzögerung an. Nachrichten im WebOTP-Format werden auf jedem Android-17-Gerät zurückgehalten. Siehe [docs/setup-android.md](docs/setup-android.md#android-17-otp-sms-hold) (Englisch).
</details>

<details>
<summary><b>Schickt es jemals eine Bank-TAN automatisch ab?</b></summary>

Nein. Finanzdienste sind als „nie automatisch abschicken“ markiert, und jede Nachricht, die eine TAN, Zahlung oder Überweisung erwähnt, wird nur als Vorschlag angeboten.
</details>

## Roadmap

**Geplant für 1.1**

- Anmeldung mit Google und Microsoft direkt in der Android-App und in der Erweiterung. App-Passwörter, eine eigene App-Registrierung in Microsoft Entra und die Kopplung mit dem PC sind dann nicht mehr nötig.
- Der Companion wird optional. Er wird nur noch gebraucht, um SMS-Codes in Chrome auf dem PC bereitzustellen.

**Später**

- Englische Oberfläche für den Einrichtungsassistenten und die Erweiterung
- Kopplung per QR-Code als Alternative zu `adb` und manueller Eingabe
- Beliebige IMAP-Anbieter (zum Beispiel GMX, WEB.DE, Yahoo, Proton Mail Bridge)
- Geschäfts- und Schulkonten von Microsoft 365
- Companion für macOS und Linux
- Versionen für Firefox und Edge
- Einträge im Chrome Web Store und bei F-Droid

Die Änderungen jeder Version stehen in [CHANGELOG.md](CHANGELOG.md) (Englisch).

## Mitwirken

Beiträge sind willkommen, insbesondere neue Einträge für die Dienste-Tabelle und Testfälle für die Code-Erkennung. Vor einem Pull Request bitte [CONTRIBUTING.md](CONTRIBUTING.md) und den [Verhaltenskodex](CODE_OF_CONDUCT.md) lesen und die Tests ausführen:

```powershell
cd companion
npm test
```

Keine echten Codes, Telefonnummern, Mailadressen oder Tokens in Issues, Tests oder Screenshots verwenden.

## Lizenz

Code Autofill steht unter der [MIT-Lizenz](LICENSE).

Code Autofill ist ein unabhängiges Projekt und steht in keiner Verbindung zu Google, Microsoft oder den in diesem Repository genannten Diensten.
