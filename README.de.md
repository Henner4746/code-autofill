<div align="center">

<img src="assets/logo.svg" alt="Codehop Logo" width="96" height="96">

# Codehop

**2FA-Code-Autofill für Android und Chrome.** Einmalcodes aus SMS und Mail, genau dort eingefügt, wo sie hingehören, und nur auf der Seite, die sie geschickt hat.

<sub>Früher Code Autofill. Geändert hat sich nur der angezeigte Name; Paket-ID, Erweiterungs-ID und Einstellungen bleiben gleich.</sub>

[![CI](https://img.shields.io/github/actions/workflow/status/Henner4746/code-autofill/ci.yml?branch=main&label=CI)](https://github.com/Henner4746/code-autofill/actions/workflows/ci.yml)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/Henner4746/code-autofill/badge)](https://scorecard.dev/viewer/?uri=github.com/Henner4746/code-autofill)
[![Neueste Version](https://img.shields.io/github/v/release/Henner4746/code-autofill?label=release)](https://github.com/Henner4746/code-autofill/releases/latest)
[![Lizenz](https://img.shields.io/github/license/Henner4746/code-autofill)](LICENSE)
[![Plattformen](https://img.shields.io/badge/platforms-Android%20%7C%20Chrome%20%7C%20Windows-informational)](#voraussetzungen)

[English](README.md) | Deutsch

<br>

<img src="assets/demo.png" alt="Eine Contoso-Login-Seite fragt nach einem Code. Die Vorschlagsleiste bietet den passenden Contoso-Code an und verdeckt einen Fabrikam-Code mit Phishing-Warnung. Kurz darauf ist der Code eingefügt und abgeschickt." width="820">

<sub>Der SMS-Code von Contoso wird auf <code>login.contoso.com</code> eingefügt und abgeschickt. Der Fabrikam-Code bleibt verdeckt, weil er zu einer anderen Seite gehört.</sub>

</div>

## Inhalt

- [Überblick](#überblick)
- [Funktionen](#funktionen)
- [Funktionsweise](#funktionsweise)
- [Im Vergleich](#im-vergleich)
- [Voraussetzungen](#voraussetzungen)
- [Installation](#installation)
- [Konfiguration](#konfiguration)
- [Sicherheitsmodell](#sicherheitsmodell)
- [Datenschutz](#datenschutz)
- [Unterstützte Dienste](#unterstützte-dienste)
- [Häufige Fragen](#häufige-fragen)
- [Roadmap](#roadmap)
- [Mitwirken](#mitwirken)
- [Lizenz](#lizenz)

## Überblick

Codehop nimmt Einmalcodes aus SMS, Gmail und Outlook.com entgegen, sobald sie eintreffen, und bietet sie dort an, wo man sich anmeldet: auf Android in der Vorschlagsleiste der Tastatur und in Chrome auf dem PC. Gehört ein Code zur Seite im aktiven Tab, fügt die Erweiterung ihn ein und schickt das Formular ab.

Das in Chrome eingebaute SMS-Autofill funktioniert nur auf Seiten, die das WebOTP-Format verwenden, und Passwortmanager lesen keine Mails. Codehop deckt beides ab und bindet jeden Code an den Dienst, der ihn gesendet hat: Automatisch eingefügt wird ein Code nur auf den Login-Domains dieses Dienstes.

Codehop hat kein eigenes Konto und keinen eigenen Server. Zum Lesen der Mails meldet man sich mit dem vorhandenen Google- oder Microsoft-Konto an; App oder Erweiterung lesen das Postfach dann direkt bei Google oder Microsoft, nur lesend. Wahlweise übernimmt ein Companion-Dienst auf dem eigenen Windows-PC das Lesen der Mails und empfängt SMS vom Handy. Codes liegen nur im Arbeitsspeicher und werden nach 10 Minuten verworfen.

Das Projekt besteht aus drei Komponenten. Jede funktioniert für sich; der Companion ist optional.

| Komponente | Pfad | Aufgabe |
|---|---|---|
| Android-App | [`android/`](android), [`rust/crates/codehop-android/`](rust/crates/codehop-android) | Bedienoberfläche und Systemdienste in Kotlin, die Logik in einer Rust-Bibliothek. Erkennt Codes in eingehenden SMS, liest nach der Anmeldung Gmail und Outlook.com, bietet Codes in der Vorschlagsleiste der Tastatur, über die Zwischenablage und einen optionalen Autofill-Dienst an. Kann SMS an den Companion weiterleiten. |
| Chrome-Erweiterung | [`extension/`](extension) | Erweiterung mit Manifest V3, deren Entscheidungen aus dem Rust-Code kommen, als WebAssembly übersetzt ([`extension/wasm/`](extension/wasm), gebaut aus [`rust/crates/codehop-wasm/`](rust/crates/codehop-wasm)). Erkennt Code-Felder, liest nach der Anmeldung Gmail und Outlook.com, fügt Codes ein, schickt Formulare ab und zeigt die Vorschlagsleiste. Kann zusätzlich Codes vom Companion empfangen. |
| Companion (optional) | [`rust/crates/codehop-companion/`](rust/crates/codehop-companion) | Ein einzelnes Windows-Programm, `codehop-companion.exe`, ohne weitere Laufzeitumgebung. Empfängt SMS vom Handy und bringt diese Codes in Chrome. Kann außerdem Gmail über IMAP und Outlook.com über Microsoft Graph mit eigenen Zugangsdaten lesen. |

Alle drei nutzen eine einzige Rust-Umsetzung der Regeln, [`rust/crates/codehop-core/`](rust/crates/codehop-core): Code-Erkennung, Absenderprüfung, Dienste-Tabelle, Bindung an die Herkunft und Vertrauensregeln. Die Architektur beschreibt [docs/maintainers/rust.md](docs/maintainers/rust.md) (Englisch).

> [!IMPORTANT]
> **Googles Überprüfung steht noch aus.** Ab Version 1.2.0 nutzt die Anmeldung mit Google und Microsoft die eigenen öffentlichen OAuth-Clients des Projekts. Lesezugriff auf Gmail ist ein eingeschränkter Bereich (restricted scope), und Google hat die App noch nicht überprüft. Bis dahin warnt Google, dass die App nicht überprüft ist, und begrenzt, wie viele Konten sich anmelden können. Lehnt Google die Anmeldung ab, kann man unter **Erweitert** in App oder Erweiterung eine eigene Google-Client-ID eintragen, wie in [Use your own OAuth client IDs](docs/own-oauth-client.md) beschrieben (Englisch, mit deutscher Kurzfassung), oder Gmail über den [Companion](#pc-dazunehmen-sms-codes-in-chrome-dazu-gmail-per-imap-und-outlook-über-den-companion) lesen, der nicht von der Registrierung des Maintainers abhängt.

## Funktionen

| Bereich | Details |
|---|---|
| Quellen | SMS auf dem Android-Handy. Gmail und Outlook.com, nach der Anmeldung direkt von App und Erweiterung gelesen (Gmail-API und Microsoft Graph, nur lesend). Mit dem Companion: Gmail über IMAP IDLE, Outlook.com über Microsoft Graph, SMS vom Handy weitergeleitet. Spam-Ordner werden ebenfalls geprüft. |
| Einfügen | In Chrome werden Codes eingefügt, sobald sie eintreffen. Unterstützt Einzelziffer-Felder, Shadow DOM sowie Eingabefelder in React, Vue und Angular. Ein passender Absenden-Knopf wird betätigt, außer auf Seiten, die man mit **Auf dieser Seite nicht automatisch absenden** ausgenommen hat. Das Popup zeigt die letzten Codes mit Countdown und bietet **Auf dieser Seite einfügen** für einen Code, der zur geöffneten Seite gehört. |
| Vorschläge | In Chrome eine Vorschlagsleiste am Code-Feld, bedienbar mit Tastatur und Screenreader. Auf Android erscheinen neue Codes in der Gboard-Vorschlagsleiste, optional auch als Inline-Vorschlag über den Autofill-Dienst, und eine Kachel in den Schnelleinstellungen kopiert den neuesten Code. |
| Android-App | Hauptbildschirm im Material-You-Stil mit dynamischen Farben und dunklem Design: der neueste Code groß und gruppiert, mit Dienst, Quelle, Alter, Vertrauenshinweis, Ablaufbalken und einem Knopf **Code kopieren**. Eine Einrichtungsliste mit **Testcode senden**, um alles mit einem Dummy-Code auszuprobieren. TalkBack liest Codes Ziffer für Ziffer vor; die Ansichten funktionieren bei 200 % Schriftgröße. |
| Geräteübergreifend | Mit dem Companion wird ein Code, der auf einem Gerät benutzt wurde, auf den anderen ausgegraut: in Chrome eingefügt oder auf dem Handy kopiert, verschwindet seine Benachrichtigung, und die Zwischenablage des Handys wird geleert. |
| Sprachen | Android-App, Chrome-Erweiterung und Companion sind auf Englisch und auf Deutsch, wenn Gerät, Browser oder System auf Deutsch eingestellt sind. |
| Herkunftsbindung | Ein Code wird nur dann automatisch eingefügt, wenn er zum selben Dienst gehört wie die Seite im Tab. Codes anderer Dienste werden verdeckt und mit einer Warnung angezeigt. |
| Absenderprüfung | Mail-Codes gelten nur als vertrauenswürdig, wenn der oberste `Authentication-Results`-Header DMARC-pass oder passendes DKIM-pass zeigt. |
| Schutz bei Finanzdiensten | Codes von Banken, Zahlungsdiensten und Krypto-Börsen sowie Nachrichten, die eine TAN oder Zahlung erwähnen, werden nie automatisch abgeschickt. |
| Erkennung | Versteht das WebOTP-Format `@domain #code` und Code-Schlüsselwörter in vielen Sprachen. Beträge, Datumsangaben, Telefon- und Bestellnummern werden herausgefiltert. |
| Speicherung | Codes bleiben 10 Minuten im Arbeitsspeicher. Anmelde-Tokens sind auf dem Handy mit einem Schlüssel aus dem Android-Keystore verschlüsselt, Zugangsdaten des Companion mit Windows DPAPI. Protokolle zeigen höchstens die ersten zwei Zeichen eines Codes und nie den Text einer Nachricht. Auf dem Handy verbergen Benachrichtigungen die Ziffern auf dem Sperrbildschirm, und kopierte Codes sind als vertraulich markiert und werden bei Ablauf aus der Zwischenablage gelöscht. |
| Netzwerk | App und Erweiterung sprechen nur mit Google und Microsoft. Mit dem Companion erreicht das Handy den PC im lokalen Netz oder über Tailscale. Ohne Portfreigabe und ohne fremden Relay-Server. |

<div align="center">
  <img src="assets/screenshots/11_hero_de_dark.png" alt="Codehop-Hauptbildschirm im dunklen Design auf Deutsch: der neueste Code 739 201 aus einer SMS groß, mit dem Hinweis Bank- oder Zahlungscode, Ablaufbalken und dem Knopf Code kopieren; darunter ein früherer Amazon-Code; die Einrichtung zeigt Alles eingerichtet." width="260">
  <img src="assets/screenshots/03_hero_light.png" alt="Derselbe Hauptbildschirm im hellen Design (englische Oberfläche)." width="260">
  <img src="assets/screenshots/01_empty_light.png" alt="Der Hauptbildschirm vor dem ersten Code (englische Oberfläche): Warten auf Codes mit SMS als aktiver Quelle, Einrichtung vollständig, darunter die Konten Gmail und Outlook mit den Anmeldeknöpfen." width="260">
  <br><sub>Die Android-App. Der neueste Code ist hier ein Bank-Code, deshalb ist er markiert und wird nicht automatisch kopiert.</sub>
</div>

<div align="center">
  <img src="assets/keyboard-strip.png" alt="Android-Handy: Ein Gmail-Code erscheint als Benachrichtigung und als zwei Einträge in der Vorschlagsleiste der Tastatur, einer vom Autofill-Dienst und einer aus der Zwischenablage." width="720">
</div>

## Funktionsweise

**Handy und Erweiterung allein.** Die Android-App erkennt Codes in eingehenden SMS direkt auf dem Handy. Nach der Anmeldung prüft sie Gmail und Outlook.com 2 Minuten lang alle 3 Sekunden, wenn ein Code erwartet wird (man öffnet die App, ein Code-Feld fragt nach Autofill oder man tippt auf die Kachel in den Schnelleinstellungen), alle 20 Sekunden, solange der Bildschirm an ist, und gar nicht bei ausgeschaltetem Bildschirm. Codes aus dem Spam, von nicht geprüften Absendern, von Finanzdiensten oder mit TAN-Bezug werden mit Hinweis angezeigt, aber nie automatisch kopiert oder über der Tastatur angeboten. Die Chrome-Erweiterung prüft das Postfach, wenn eine Seite ein Code-Feld zeigt, und wendet dieselben Regeln an wie der Companion: Sie ermittelt den absendenden Dienst, prüft den Mail-Absender und schickt Codes aus dem Spam, von Finanzdiensten oder mit TAN-Bezug nie automatisch ab. Auf dem Handy gibt es keine Webseite zum Abgleich; Codes erscheinen dort als Vorschlag, und man entscheidet selbst, wo man sie verwendet.

**Mit dem Companion.** Die Android-App leitet SMS, die einen Code enthalten, an den Companion auf dem PC weiter, der den Code per Loopback-WebSocket an Chrome schickt. Der Companion kann außerdem Gmail über IMAP IDLE lesen und Outlook.com alle 20 Sekunden abfragen; Mail-Codes liefert er auch an das Handy. Wird ein Code auf einem Gerät benutzt, sagt der Companion es den anderen, sodass er überall ausgegraut ist.

<div align="center">
  <img src="assets/architecture.svg" alt="Architektur mit Companion: SMS (über die Android-App), Gmail (IMAP IDLE) und Outlook.com (Microsoft Graph) beliefern den Companion auf dem PC. Der Companion erkennt den Code, prüft den Absender, ordnet Login-Domains zu, wendet die Regeln an und hält den Code 10 Minuten im Arbeitsspeicher. Per Loopback-WebSocket gehen Codes an die Chrome-Erweiterung, per Long-Polling an die Android-App." width="900">
  <br><sub>Der Weg über den Companion. Ohne Companion führen App und Erweiterung dieselben Schritte selbst aus.</sub>
</div>

Auf jedem Weg wird der absendende Dienst über den SMS-Absendernamen, die geprüfte Mail-Domain oder die WebOTP-Herkunft ermittelt. Die [Dienste-Tabelle](docs/services.md) ordnet jedem Dienst die Domains zu, auf denen seine Codes gelten. Passt dieser Dienst zur Seite im aktiven Tab, fügt die Erweiterung den Code ein und schickt das Formular ab; andernfalls wird der Code nur als Vorschlag angeboten.

Die vollständige Pipeline, die Bewertungsregeln und die Entscheidungstabelle für das automatische Absenden beschreibt [docs/how-it-works.md](docs/how-it-works.md) (Englisch).

## Im Vergleich

Auch andere Werkzeuge füllen oder kopieren Einmal-Codes. Die Tabelle vergleicht die Eigenschaften, um die herum Codehop gebaut ist. Sie gibt die unten genannten Quellen mit Stand Dezember 2026 wieder; Funktionen ändern sich, Korrekturen sind willkommen.

| | Ursprungsbindung | Outlook.com | SMS vom Handy zum PC | Ohne Google-Konto nutzbar | Open Source |
|---|---|---|---|---|---|
| **Codehop** | Ja, für jeden Code: automatisch nur auf den Login-Domains des sendenden Dienstes | Ja, direkte Anmeldung über Microsoft Graph | Ja, zu Chrome unter Windows mit dem optionalen Companion | Ja für SMS und Outlook.com; Gmail braucht das eigene Google-Konto | Ja, MIT |
| **Apple Security Code AutoFill**[^apple-otc][^apple-mac][^apple-mail] | Für SMS im domaingebundenen Format `@example.com #123456` | Codes aus Konten, die in Apple Mail eingerichtet sind (ab iOS 17 bzw. macOS Sonoma) | Auf einen Mac, von einem iPhone, das seine SMS weiterleitet | Ja; nur Apple-Geräte | Nein |
| **Google Messages und Chrome WebOTP**[^messages][^webotp] | Für SMS im WebOTP-Format `@example.com #123456`, in Chrome | Nein | Nur SMS im WebOTP-Format, zu Chrome am Desktop, das mit demselben Google-Konto angemeldet ist wie Chrome auf dem Handy | Für Messages nicht dokumentiert; WebOTP geräteübergreifend: nein | Nein |
| **Chrome-Flag „Enable Gmail OTP Autofill“**[^gmail-otp] | Nicht dokumentiert | Nein, nur Gmail | Nein | Nein, liest Gmail | Experimentell und standardmäßig aus (Chrome Canary) |
| **Passwortmanager** (eingebautes TOTP)[^bitwarden][^keepassxc] | Ja, für selbst erzeugte Codes, passend zur gespeicherten Website | Nein, sie lesen keine Mails | Nein | Ja | Teils, zum Beispiel Bitwarden und KeePassXC |
| **Copy SMS Code** (OTP Helper, F-Droid)[^otphelper] | Nein; Codes landen in der Zwischenablage | Indirekt, über Benachrichtigungen einer Mail-App | Nein | Ja | Ja, AGPL-3.0 |
| **2FHey**, **MessAuto** (macOS)[^2fhey][^messauto] | Nein; Codes werden kopiert oder ins aktive Feld eingefügt | 2FHey: nein. MessAuto: Konten in Apple Mail | Auf einen Mac, dessen Nachrichten-App die SMS des iPhones empfängt | Ja | Ja: 2FHey CC0-1.0 (fertige App separat verkauft), MessAuto MIT |

Jedes Werkzeug hat Stärken, die die Tabelle nicht zeigt: Die Funktionen von Apple und Google brauchen keine zusätzliche App, und Passwortmanager schützen Konten ganz ohne SMS oder Mail. Wo ein Dienst eine Authenticator-App oder einen Passkey anbietet, ist das weiterhin die stärkere Wahl.

[^apple-otc]: Apple Developer, [One-time codes](https://developer.apple.com/documentation/security/one-time-codes).
[^apple-mac]: MacRumors, [How to use Security Code AutoFill in iOS 12 and macOS Mojave](https://www.macrumors.com/how-to/use-secure-code-autofill-ios-12-macos-mojave/).
[^apple-mail]: Techlicious, [Safari's new feature auto-fills verification codes](https://www.techlicious.com/blog/effortless-logins-safaris-new-feature-auto-fills-verification-codes/).
[^messages]: Google Messages-Hilfe, [More features in Google Messages](https://support.google.com/messages/answer/10456318) (Bestätigungscodes kopieren).
[^webotp]: Chrome for Developers, [Verify phone numbers on the web with the WebOTP API](https://developer.chrome.com/docs/identity/web-apis/web-otp).
[^gmail-otp]: PiunikaWeb, [Chrome testing Gmail OTP autofill](https://piunikaweb.com/2026/08/26/chrome-testing-gmail-otp-autofill/) (August 2026).
[^bitwarden]: Bitwarden Help, [Integrated authenticator](https://bitwarden.com/help/integrated-authenticator/).
[^keepassxc]: [KeePassXC](https://keepassxc.org/).
[^otphelper]: F-Droid, [Copy SMS Code - OTP Helper](https://f-droid.org/packages/io.github.jd1378.otphelper/); Quellcode unter [jd1378/otphelper](https://github.com/jd1378/otphelper).
[^2fhey]: [SoFriendly/2fhey](https://github.com/SoFriendly/2fhey).
[^messauto]: [LeeeSe/MessAuto](https://github.com/LeeeSe/MessAuto).

## Voraussetzungen

| Komponente | Voraussetzung |
|---|---|
| Android-App | Android 11 (API-Level 30) oder neuer |
| Chrome-Erweiterung | Google Chrome 116 oder neuer. Brave und Microsoft Edge funktionieren genauso; siehe [docs/setup-chrome.md](docs/setup-chrome.md#brave-and-microsoft-edge) (Englisch). |
| Mailkonten | Ein Google-Konto (Gmail) oder ein persönliches Microsoft-Konto (Outlook.com, Hotmail, Live). Die direkte Anmeldung braucht weder App-Passwort noch eigene App-Registrierung. |
| Companion (optional) | Windows 10 oder 11. Das Release ist ein einzelnes 64-Bit-Programm (`codehop-companion.exe`) und braucht keine weitere Laufzeitumgebung; zum Bauen aus dem Quellcode braucht man [Rust](https://rustup.rs) 1.85 oder neuer. Seine eigenen Mail-Quellen brauchen ein Gmail-App-Passwort oder eine kostenlose App-Registrierung in Microsoft Entra; siehe [Gmail](docs/setup-gmail.md) und [Outlook](docs/setup-outlook.md). |

Jede Komponente lässt sich allein nutzen: die App ohne PC, die Erweiterung ohne Handy, oder alle drei zusammen.

### Android 17 und das Ziel-API-Level

Android 17 hält SMS mit Einmalcodes bis zu drei Stunden vor SMS-lesenden Apps zurück. Bei gewöhnlichen Code-SMS betrifft das nur Apps mit Ziel-API-Level 37 oder höher. Codehop bleibt deshalb bewusst bei Ziel-API-Level 36, damit gewöhnliche Code-SMS auch unter Android 17 sofort ankommen. SMS im WebOTP-Format (`@example.com #123456`) werden auf jedem Android-17-Gerät zurückgehalten, unabhängig vom Ziel-API-Level. Mail-Codes sind nicht betroffen. Das Ziel wird erst angehoben, wenn Store-Regeln es verlangen; diese README beschreibt dann, was sich ändert. Details: [docs/setup-android.md](docs/setup-android.md#android-17-otp-sms-hold) (Englisch).

## Installation

Builds der Android-App, der Erweiterung und des Companions liegen dem [neuesten Release](https://github.com/Henner4746/code-autofill/releases/latest) bei. GitHub Actions baut jedes Release aus dem getaggten Quellcode: `codehop-<version>.apk`, `codehop-chrome-extension-<version>.zip` und `codehop-companion.exe` kommen mit `SHA256SUMS.txt` und Herkunftsnachweisen (Build Provenance Attestations). Ab 2.0.0 erscheint der Companion als diese einzelne ausführbare Datei. Wie man sie prüft: [docs/maintainers/releasing.md](docs/maintainers/releasing.md#5-verify-checksums-and-attestations) (Englisch).

> [!NOTE]
> Die Android-App, die Erweiterung und der Companion sind auf Englisch und Deutsch verfügbar. Die App richtet sich nach der Gerätesprache, die Erweiterung nach der Sprache des Browsers und der Companion nach dem Gebietsschema des Systems (festlegen mit `CODEHOP_LANG=en` oder `de`).

### Nur Handy: Anmeldung mit Google oder Microsoft

1. Die App auf einem dieser Wege installieren:
   - **GitHub Releases.** Die APK aus dem [neuesten Release](https://github.com/Henner4746/code-autofill/releases/latest) herunterladen und auf dem Handy öffnen. Diese APK hält sich selbst aktuell: Etwa einmal am Tag, bevorzugt über WLAN, fragt sie bei GitHub nach einem neueren Release, lädt es im Hintergrund und prüft es gegen die signierte `update.json` des Releases. Dann meldet eine Benachrichtigung **Codehop X.Y.Z ist bereit**; ein Tippen installiert es nach Androids eigener Rückfrage (beim ersten Mal fragt Android, ob Codehop Apps installieren darf). Codes, Anmeldungen und Einstellungen bleiben erhalten. Unter **Erweitert** stehen die letzte Suche, **Nach Updates suchen** und der Schalter **Automatisch nach Updates suchen**.
   - **Obtainium.** Die App in [Obtainium](https://github.com/ImranR98/Obtainium) mit der Repository-Adresse `https://github.com/Henner4746/code-autofill` hinzufügen, um Updates direkt aus GitHub Releases zu erhalten. Obtainium installiert dieselbe APK; den Schalter **Automatisch nach Updates suchen** in der App kannst du dann ausschalten.
   - **Aus dem Quellcode.** `android/` mit Android Studio oder `gradlew assembleDebug` bauen.
2. Die Berechtigungen für SMS und Benachrichtigungen erteilen, wenn die App danach fragt.
3. Unter **Konten** auf **Mit Google anmelden** oder **Mit Microsoft anmelden** tippen und im Browser bestätigen. Die App fragt nur nach Lesezugriff auf die Mails.
4. Optional: **Einrichtung** aufklappen und **Testcode senden** antippen, um zu sehen, wie ein Code ankommt, und die Kachel **Codehop** zu den Schnelleinstellungen hinzufügen.

Warnt Google, dass die App nicht überprüft ist, oder lehnt die Anmeldung ab, gelten der Hinweis im [Überblick](#überblick) und die [häufigen Fragen](#häufige-fragen).

> [!NOTE]
> Ab Android 13 können Berechtigungen für nicht aus dem Play Store installierte Apps als eingeschränkte Einstellung gesperrt sein. Ab Android 15 betrifft das auch den SMS-Zugriff. Unter **Einstellungen > Apps > Codehop** das Menü oben rechts öffnen, **Eingeschränkte Einstellungen zulassen** wählen und die Berechtigung erneut erteilen.

Details, auch zu Akku-Einstellungen und dem optionalen Autofill-Dienst: [docs/setup-android.md](docs/setup-android.md) (Englisch).

### PC dazunehmen: SMS-Codes in Chrome, dazu Gmail per IMAP und Outlook über den Companion

**Chrome-Erweiterung.** Die Erweiterung ist noch nicht im Chrome Web Store gelistet und wird als entpackte Erweiterung geladen.

1. Das ZIP der Erweiterung aus dem [neuesten Release](https://github.com/Henner4746/code-autofill/releases/latest) herunterladen und entpacken oder den Ordner `extension/` aus dem Repository verwenden.
2. `chrome://extensions` öffnen und den **Entwicklermodus** einschalten.
3. **Entpackte Erweiterung laden** wählen und den entpackten Ordner auswählen.
4. In den Optionen mit Google oder Microsoft anmelden. Mail-Codes erreichen Chrome dann ohne Companion.

Details: [docs/setup-chrome.md](docs/setup-chrome.md) (Englisch).

**Companion (optional).** Der Companion wird gebraucht, um SMS-Codes vom Handy in Chrome zu bekommen. Er kann außerdem Gmail über IMAP mit einem App-Passwort und Outlook.com mit einer eigenen App-Registrierung in Microsoft Entra lesen, unabhängig von den OAuth-Registrierungen des Maintainers.

`codehop-companion.exe` aus dem [neuesten Release](https://github.com/Henner4746/code-autofill/releases/latest) herunterladen und in einen Ordner legen, in dem es bleiben kann: Die Autostart-Aufgabe startet das Programm von diesem Pfad. Dann in PowerShell in diesem Ordner:

```powershell
.\codehop-companion.exe setup     # zeigt die Tokens, bietet dann Gmail, Outlook und Handy an; jeder Teil lässt sich überspringen
.\codehop-companion.exe           # im Vordergrund starten (wie "run"); Strg+C beendet ihn
```

Die Befehle unten sind als `codehop-companion <Befehl>` geschrieben; sie werden genauso ausgeführt, oder man nimmt den Ordner in `PATH` auf. Um das Programm stattdessen aus dem Quellcode zu bauen: `git clone https://github.com/Henner4746/code-autofill.git`, dann `cd code-autofill\rust` und `cargo build --release -p codehop-companion`; das Programm liegt danach unter `rust\target\release\codehop-companion.exe`.

Zum Prüfen der Einrichtung `codehop-companion doctor` ausführen: ein Selbsttest, der nur liest und nichts ändert. Er prüft die Version des Companions, Konfiguration, Tokens, gespeicherte Geheimnisse, die Erreichbarkeit von Gmail und Outlook, den Port, die automatischen Updates, die Autostart-Aufgabe und die Firewall-Regel und zeigt je eine Zeile OK, WARN oder FAIL mit einem Lösungshinweis für jedes Problem. `codehop-companion --version` zeigt die Version.

Damit der Companion bei jeder Windows-Anmeldung unsichtbar startet und nach einem Absturz neu startet, `codehop-companion autostart install` ausführen. Das richtet die Aufgabe „Codehop“ in der Aufgabenplanung ein, die `codehop-companion.exe run --log` startet und `companion.log` in den Konfigurationsordner schreibt (standardmäßig `%USERPROFILE%\.code-autofill`). Entfernt wird die Aufgabe mit `codehop-companion autostart remove`; mit `--what-if` zeigt jeder der beiden Befehle nur, was er ändern würde. Nach dem Verschieben des Programms `autostart install` erneut ausführen. Einzelne Teile lassen sich später mit `codehop-companion setup gmail`, `setup outlook`, `setup phone` oder `setup tokens` einrichten.

**Updates.** Der Companion aktualisiert sich selbst. Einige Minuten nach dem Start und danach einmal am Tag fragt er bei GitHub nach dem neuesten veröffentlichten Release und installiert ein neueres nur, wenn dessen `update.json` mit dem im Programm eingebauten Codehop-Release-Schlüssel signiert ist und die geladene Datei die signierte Größe und SHA-256 hat. Solange ein Code wartet, wartet er; dann startet er sich im Hintergrund neu und kehrt zur vorherigen Version zurück, wenn die neue nicht hochkommt. Die Anfrage enthält keine persönlichen Daten, nur die Version im User-Agent (siehe [PRIVACY.md](PRIVACY.md)). `codehop-companion update` prüft und installiert sofort, `codehop-companion update --check` meldet nur, und `doctor` zeigt die letzte Prüfung. Abschalten: `"autoUpdate": false` in `config.json` eintragen. Der Ordner des Programms muss für deinen Windows-Benutzer beschreibbar sein (zum Beispiel `%LOCALAPPDATA%\Programs\Codehop`, nicht `C:\Program Files`).

Umstieg vom Node.js-Companion aus 1.x: Konfiguration, Gmail-App-Passwort und Outlook-Anmeldung in `%USERPROFILE%\.code-autofill` werden unverändert übernommen. Die `npm run`-Skripte sind jetzt Unterbefehle des Programms, und `codehop-companion autostart install` ersetzt eine Autostart-Aufgabe, die noch den Node.js-Companion startet.

Erweiterung verbinden: In den Optionen unter **Erweitert** den Abschnitt zum Code-Dienst auf dem PC aufklappen, den Erweiterungs-Token aus `codehop-companion setup tokens` eintragen und den Standardport `47823` beibehalten.

Handy koppeln: `codehop-companion setup phone` ausführen. Ist das Handy per USB mit `adb` verbunden, koppelt der Assistent es automatisch. Andernfalls zeigt er Server-Adresse und Handy-Token zum Eintragen unter **Erweitert** in der App an. Damit das Handy den PC erreicht, den Port für private Netzwerke freigeben (PowerShell als Administrator):

```powershell
New-NetFirewallRule -DisplayName "Codehop companion" -Direction Inbound -Protocol TCP -LocalPort 47823 -Profile Private -Action Allow
```

Anleitungen für die Quellen: [Gmail](docs/setup-gmail.md), [Outlook.com](docs/setup-outlook.md). Kopplung, Firewall und Tailscale: [docs/setup-android.md](docs/setup-android.md#add-your-pc-pair-with-the-companion) (Englisch).

## Konfiguration

App und Erweiterung speichern ihre Einstellungen auf dem Gerät. Der Companion speichert seine Konfiguration in `%USERPROFILE%\.code-autofill\config.json`. Der Ordner lässt sich mit der Umgebungsvariablen `CODE_AUTOFILL_HOME` ändern. Verschlüsselte Zugangsdaten liegen im selben Ordner.

Die Dokumentation ist auf Englisch:

| Dokument | Inhalt |
|---|---|
| [docs/setup-android.md](docs/setup-android.md) | Anmeldung, App-Berechtigungen, Autofill-Dienst, Schnelleinstellungs-Kachel, Testcode, Kopplung mit dem Companion, Firewall, Tailscale |
| [docs/setup-chrome.md](docs/setup-chrome.md) | Installation der Erweiterung, Anmeldung, Companion-Token, Berechtigungen |
| [docs/setup-gmail.md](docs/setup-gmail.md) | Gmail per direkter Anmeldung oder über den Companion (App-Passwort, IMAP-Ordner) |
| [docs/setup-outlook.md](docs/setup-outlook.md) | Outlook.com per direkter Anmeldung oder über den Companion (App-Registrierung in Entra) |
| [docs/own-oauth-client.md](docs/own-oauth-client.md) | Eigenes Google-Projekt und eigene Microsoft-App-Registrierung, einzutragen unter **Erweitert** |
| [docs/how-it-works.md](docs/how-it-works.md#configuration-reference) | Pipeline, Entscheidungstabelle und Konfigurationsreferenz des Companion |
| [docs/api.md](docs/api.md) | HTTP- und WebSocket-API des Companion, SMS-Weiterleitungen von Drittanbietern, HMAC-Signaturen |
| [docs/services.md](docs/services.md) | Dienste-Tabelle und Ergänzungen über `services.local.json` |

## Sicherheitsmodell

Ein Autofill für Einmalcodes darf nicht zum Werkzeug für deren Phishing werden. App, Erweiterung und Companion setzen diese Regeln durch:

- **Herkunftsbindung.** Ein Code wird nur dann automatisch eingefügt und abgeschickt, wenn der Host der Seite im Tab eine der Login-Domains seines Dienstes ist oder eine Subdomain davon. Eingebettete Frames können keine andere Herkunft vortäuschen. Automatisch eingefügt werden nur Codes, die jünger als 5 Minuten sind.
- **Warnung bei Abweichung.** Ein Code, der zu einem anderen Dienst gehört als die aktuelle Seite, wird verdeckt angezeigt und erst nach zwei bewussten Klicks eingefügt.
- **Geprüfte Mail-Absender.** Mail-Codes werden nur bei DMARC-pass oder passendem DKIM-pass im obersten `Authentication-Results`-Header automatisch abgeschickt. Absenderdomains von Freemail-Anbietern werden nie einer Webseite zugeordnet.
- **Eingeschränkte Kategorien.** Codes aus dem Spam-Ordner, von Finanzdiensten und aus Nachrichten, die eine TAN, Zahlung oder Überweisung erwähnen, werden angeboten, aber nie automatisch abgeschickt.
- **Nur lesender Mailzugriff.** Die direkte Anmeldung fordert bei Google nur `gmail.readonly` und bei Microsoft nur `Mail.Read` an. Nichts wird als gelesen markiert, verschoben oder gelöscht.
- **Keine Speicherung von Codes.** Codes existieren nur im Arbeitsspeicher und verfallen nach 10 Minuten. Protokolle zeigen höchstens die ersten zwei Zeichen eines Codes, gefolgt von einer festen Maske, und nie einen Betreff oder Nachrichtentext.
- **Privat auf dem Handy.** Benachrichtigungen verbergen die Ziffern auf dem Sperrbildschirm. Kopierte Codes sind als vertraulich markiert und werden bei Ablauf aus der Zwischenablage gelöscht. Die Kachel in den Schnelleinstellungen zeigt Dienst und Alter eines Codes, nie seine Ziffern.
- **Überall dieselben Regeln.** Android-App, Erweiterung und Companion nutzen eine einzige Rust-Umsetzung (`codehop-core`) der Absenderprüfung und der Regeln für Spam, Finanzdienste und TANs, geprüft mit gemeinsamen Testfällen.
- **Kopplung nur im eigenen Netz.** Ein Kopplungslink zeigt sein Ziel und braucht eine Bestätigung; akzeptiert werden nur Loopback-, private LAN- und Tailscale-Adressen mit einem Token von mindestens 16 Zeichen. Der SMS-Endpunkt des Companion verlangt den Handy-Token, nimmt höchstens 4 KB pro Nachricht und 30 Nachrichten pro Minute an und verwirft den SMS-Text direkt nach der Erkennung.
- **Verschlüsselte Zugangsdaten.** Auf dem Handy sind Anmelde-Tokens mit AES-256-GCM und einem Schlüssel aus dem Android-Keystore verschlüsselt. Im Companion sind das Gmail-App-Passwort und die Microsoft-Tokens mit Windows DPAPI für das aktuelle Windows-Benutzerkonto verschlüsselt.
- **Getrennte Companion-Tokens.** Der Erweiterungs-Token wird nur über Loopback und nur von einer `chrome-extension://`-Herkunft akzeptiert. Geräte im Netzwerk brauchen einen eigenen Handy-Token, der nur für die Handy-Endpunkte gilt. Tokens werden in konstanter Zeit verglichen.
- **Optionales HMAC.** Ist `smsHmacSecret` gesetzt, muss jede SMS-Zustellung an den Companion einen gültigen `X-Signature`-Header tragen.

Das Bedrohungsmodell und seine Grenzen beschreiben [SECURITY.md](SECURITY.md) und [docs/how-it-works.md](docs/how-it-works.md#security-model) (Englisch). Sicherheitslücken bitte wie in [SECURITY.md](SECURITY.md) beschrieben vertraulich melden, nicht über ein öffentliches Issue.

## Datenschutz

Codehop hat keinen eigenen Server: kein Codehop-Konto, keine Analyse, keine Werbung. Die Android-App liest eingehende SMS, und App und Chrome-Erweiterung lesen Mails direkt bei Google oder Microsoft, nur lesend und nur, um Einmal-Codes zu finden. Die Verarbeitung findet ausschließlich auf deinem Gerät statt oder, mit dem optionalen Companion, auf deinem eigenen PC. Codes liegen höchstens 10 Minuten im Arbeitsspeicher und werden nie auf die Festplatte geschrieben oder an jemanden gesendet. Die Nutzung und Weitergabe von Informationen, die Codehop über Google-APIs erhält, entspricht der [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy), einschließlich der Anforderungen zur eingeschränkten Nutzung (Limited Use).

Die vollständige Erklärung mit allen Berechtigungen und der Angabe für den Chrome Web Store steht in [PRIVACY.md](PRIVACY.md) (Englisch, mit deutschem Abschnitt) und auf der [Projekt-Website](https://henner4746.github.io/code-autofill/privacy.html).

## Unterstützte Dienste

Die eingebaute Dienste-Tabelle umfasst 78 Dienste, darunter Microsoft, Google, Apple, Amazon, GitHub, Discord, Steam, PayPal, Cloudflare und viele deutsche Anbieter. Jeder Eintrag ordnet SMS-Absendernamen und Mail-Domains allen Domains zu, auf denen der Code gilt.

Codes von Absendern außerhalb der Tabelle funktionieren ebenfalls: Bei geprüften Mails gilt die Domain des Absenders als Login-Domain, alle anderen Codes erscheinen als Vorschlag. Mit dem Companion lassen sich weitere Dienste in einer `services.local.json` neben `codehop-companion.exe` oder in `%USERPROFILE%\.code-autofill` festlegen.

Die vollständige Liste steht in [docs/services.md](docs/services.md).

## Häufige Fragen

<details>
<summary><b>Was unterscheidet das vom eingebauten Code-Autofill in Chrome?</b></summary>

Die WebOTP-Unterstützung in Chrome füllt SMS-Codes nur auf Seiten aus, die das Format `@domain #code` senden, und setzt am Desktop ein synchronisiertes Android-Handy mit Chrome voraus. Mails liest sie nicht. Codehop unterstützt dieses Format ebenso wie Codes im Fließtext, deckt Gmail und Outlook ab und funktioniert auf jeder Seite mit Code-Feld.
</details>

<details>
<summary><b>Brauche ich einen PC oder ein Android-Handy?</b></summary>

Keins von beiden setzt das andere voraus. Die Android-App funktioniert allein mit SMS und nach der Anmeldung mit Gmail und Outlook.com. Die Chrome-Erweiterung funktioniert allein mit Gmail und Outlook.com. Den Companion auf einem Windows-PC braucht man nur, um SMS-Codes vom Handy in Chrome zu bringen, oder wenn man IMAP und eine eigene App-Registrierung der direkten Anmeldung vorzieht.
</details>

<details>
<summary><b>Funktioniert es mit einem iPhone?</b></summary>

Eine iOS-App gibt es nicht, da iOS Apps keinen Zugriff auf SMS erlaubt. Die Chrome-Erweiterung funktioniert ohne Handy. Jeder Client, der mit dem Handy-Token eine Anfrage an den Endpunkt `/api/sms` des Companion senden kann, kann Nachrichten liefern; unter iOS ist das nicht getestet.
</details>

<details>
<summary><b>Werden Daten an Dritte gesendet?</b></summary>

Nein. App und Erweiterung verbinden sich nur mit Google und Microsoft, um die Anmeldung durchzuführen und die Mails zu lesen. Der Companion verbindet sich nur mit den eingerichteten Mailanbietern, und das Handy verbindet sich direkt mit dem eigenen PC. Es gibt keine Telemetrie, keine Statistik und keinen Relay-Server.
</details>

<details>
<summary><b>Warum warnt Google, die App sei nicht überprüft?</b></summary>

Google zeigt diese Warnung bei Apps, die Mailzugriff anfordern, bis die App Googles Überprüfung bestanden hat. Das Google-Projekt von Codehop hat diese Überprüfung noch nicht abgeschlossen. Zum Fortfahren **Erweitert** und dann **Weiter zu …** mit dem dort angezeigten App-Namen wählen. Mit einer eigenen Client-ID nennt die Warnung das eigene Projekt; ein Google-Projekt im Personal-Modus zeigt gar keine Warnung. Siehe [Use your own OAuth client IDs](docs/own-oauth-client.md).
</details>

<details>
<summary><b>Kostet es viel Akku?</b></summary>

Sie ruht, solange kein Code zu erwarten ist. Bei ausgeschaltetem Bildschirm fragt die Android-App keine Mails ab; SMS kommen ohne Abfrage über das System. Wenn bald ein Code gebraucht wird (ein Codefeld fragt nach Autofill, die App oder ihre Benachrichtigung wird geöffnet), prüft sie 2 Minuten lang alle 3 Sekunden, sonst bei eingeschaltetem Bildschirm alle 20 Sekunden. Die Chrome-Erweiterung prüft Mails nur, solange eine Seite ein Codefeld zeigt, und ruht sonst. Änderungen werden vorher und nachher auf einem Emulator und mit den Benchmarks im Repository gemessen; siehe [Changelog](CHANGELOG.md).
</details>

<details>
<summary><b>Schickt es jemals eine Bank-TAN automatisch ab?</b></summary>

Nein. Finanzdienste sind als „nie automatisch abschicken“ markiert, und jede Nachricht, die eine TAN, Zahlung oder Überweisung erwähnt, wird nur als Vorschlag angeboten.
</details>

## Roadmap

**Als Nächstes**

- Googles App-Überprüfung für den Gmail-Lesezugriff

**Später**

- Kopplung per QR-Code als Alternative zu `adb` und manueller Eingabe
- Beliebige IMAP-Anbieter (zum Beispiel GMX, WEB.DE, Yahoo, Proton Mail Bridge)
- Geschäfts- und Schulkonten von Microsoft 365
- Companion für macOS und Linux
- Eine Version für Firefox (Brave und Microsoft Edge nutzen schon die Chrome-Version)
- Einträge im Chrome Web Store und bei F-Droid

Die Änderungen jeder Version stehen in [CHANGELOG.md](CHANGELOG.md) (Englisch).

## Mitwirken

Beiträge sind willkommen, insbesondere neue Einträge für die Dienste-Tabelle und Testfälle für die Code-Erkennung. Vor einem Pull Request bitte [CONTRIBUTING.md](CONTRIBUTING.md) und den [Verhaltenskodex](CODE_OF_CONDUCT.md) lesen und die Tests und den Linter ausführen:

```powershell
cd rust
cargo test --workspace
cd ..\extension
node --test
cd ..
npm ci --prefix tools/lint
npx --prefix tools/lint eslint -c tools/lint/eslint.config.js .
```

Die Android-Tests, den WebAssembly-Build der Erweiterung und die Versionen der Werkzeuge beschreibt [CONTRIBUTING.md](CONTRIBUTING.md) (Englisch).

Keine echten Codes, Telefonnummern, Mailadressen oder Tokens in Issues, Tests oder Screenshots verwenden.

## Lizenz

Codehop steht unter der [MIT-Lizenz](LICENSE).

Codehop ist ein unabhängiges Projekt und steht in keiner Verbindung zu Google, Microsoft oder den in diesem Repository genannten Diensten.
