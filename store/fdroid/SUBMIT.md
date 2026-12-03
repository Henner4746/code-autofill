# Code Autofill bei F-Droid und IzzyOnDroid einreichen

Stand: 2026-12-03. Diese Anleitung ist für dich, Henrik, zum Selbermachen gedacht.
Konten anlegen, Formulare abschicken und Merge Requests öffnen machst nur du.
Die Texte zum Einfügen stehen auf Englisch, weil beide Projekte englischsprachig arbeiten.

Dateien in diesem Ordner:

| Datei | Zweck |
|---|---|
| `click.henrik.codeautofill.yml` | Build-Metadaten für das Repo `fdroiddata`. Kommt dort nach `metadata/click.henrik.codeautofill.yml`. Mit `fdroid readmeta`, `fdroid lint` und `fdroid rewritemeta` (fdroidserver 2.4.6) geprüft: keine Fehler, keine Änderungen. |
| `SUBMIT.md` | Diese Anleitung |

---

## 0. Zuerst lesen: Blocker und Risiken

1. **F-Droid verlangt drei Monate öffentliche Entwicklung (Qualitätspunkt 6).**
   Die Inclusion Policy sagt: "The application should have been actively developed for at least 3 months in public".
   Ausnahmen gibt es nur, wenn die App nachweislich Nutzer hat, der Autor schon andere F-Droid-Apps pflegt oder die App für ein Event gebaut ist.
   Das Repo ist seit dem 2026-12-03 öffentlich. Ein Merge Request vor etwa dem **2027-03-03** wird deshalb wahrscheinlich geparkt oder abgelehnt.
   Die Vorlage für Merge Requests weist ausdrücklich darauf hin ("Pay special attention to Quality point 6").
   **Empfehlung:** Bis März 2027 regelmäßig öffentlich weiterentwickeln (Commits, Releases, Issues beantworten) und dann einreichen.
   Du kannst den MR auch früher öffnen und offen schreiben, dass die App neu ist. Rechne dann aber mit Wartezeit.

2. **IzzyOnDroid lehnt KI-generierten Code ab.**
   Die App Inclusion Policy sagt: "We are strongly opposed to apps which are fully or in part created by generative AI tools." und "Vibe-coded apps will be rejected."
   Das Anfrageformular auf Codeberg hat Pflichtfelder für den Umfang der KI-Nutzung und die verwendeten Werkzeuge (z. B. Claude, ChatGPT).
   Jede Anfrage bekommt automatisch das Label `needs/llm-check`. Laut Policy kann fehlende Transparenz zur Ablehnung führen, auch nachträglich.
   Wenn der Code von Code Autofill ganz oder größtenteils von KI-Werkzeugen geschrieben wurde, wird die Anfrage sehr wahrscheinlich abgelehnt.
   **Empfehlung:** Die Felder ehrlich ausfüllen oder IzzyOnDroid auslassen. Niemals untertreiben.
   F-Droid hat (Stand 2026-12-03) keine solche Regel. Es gibt aber offene Diskussionen über ein AntiFeature für KI und eine Übergangsrichtlinie (gitlab.com/fdroid/admin Issues 641 und 699).

3. **Fastlane-Bilder sind jetzt vorhanden, aber noch nicht committet.**
   `fastlane/metadata/android/{en-US,de-DE}/images/` enthält inzwischen `icon.png` (512×512, mit Alpha), `featureGraphic.png` (1024×500, ohne Alpha)
   und `phoneScreenshots/1.png`–`4.png` (1080×1920, ohne Alpha). `icon.png` ist wichtig: Das App-Icon ist ein Vektor-Drawable (`ic_launcher.xml`),
   daraus kann F-Droid kein PNG ziehen.
   Offen: Die Screenshots sind gerenderte Mockups (keine echten Bildschirmfotos), die englischen zeigen eine übersetzte Oberfläche, obwohl die App nur Deutsch kann,
   und das Store-Icon (Schild aus `assets/logo.svg`) weicht vom echten Launcher-Icon ab. Vor dem Tag angleichen oder bewusst so lassen.
   IzzyOnDroid verlangt Icon und Screenshots. Die F-Droid-Vorlage verlangt Titel und Beschreibung und empfiehlt Bilder dringend.
   Prüfe außerdem, dass `short_description.txt` höchstens 80 Zeichen hat (aktuell 76, passt) und dass `changelogs/1.txt` höchstens 500 Zeichen hat.
   Die Bilder müssen im Commit des Tags `v1.0.0` liegen oder mit dem nächsten Release kommen.

4. **Der Tag `v1.0.0` muss den neuen Signatur-Block enthalten.**
   Im zuletzt geprüften Commit (`56fc4b2`) signiert `android/app/build.gradle.kts` Release-Builds noch mit `signingConfigs.getByName("debug")`.
   Die Arbeitskopie hat das schon ersetzt: Ohne `~/.code-autofill/signing/keystore.properties` wird unsigniert gebaut. So braucht es F-Droid.
   - Enthält der Tag diese Änderung, ist kein `prebuild` nötig (so ist die YAML-Datei geschrieben).
   - Zeigt der Tag noch auf den alten Stand, ergänze im Build-Eintrag:
     ```yaml
         prebuild: sed -i -e '/signingConfigs.getByName("debug")/d' build.gradle.kts
     ```
     Außerdem lehnt IzzyOnDroid debug-signierte APKs ab. Das Release-APK muss dann mit dem Release-Schlüssel signiert sein.

5. **Den Commit-Hash eintragen.**
   Die F-Droid-Vorlage verlangt: "The `commit` field should be the full hash. Please don't use tag or branch in commit."
   Die Datei enthält vorerst `commit: v1.0.0`, weil der Tag noch nicht existiert. Direkt vor dem MR ersetzen (siehe A3).

6. **Name des Release-APKs und Signaturschlüssel müssen passen (Reproducible Builds).**
   - `Binaries:` erwartet das Asset `code-autofill-1.0.0.apk` im GitHub-Release `v1.0.0`, also
     `https://github.com/Henner4746/code-autofill/releases/download/v1.0.0/code-autofill-1.0.0.apk`.
     Wenn das Asset anders heißt, passe die Zeile `Binaries:` an. `%v` steht für die versionName.
   - `AllowedAPKSigningKeys:` ist der SHA-256 des Zertifikats `CN=Code Autofill, O=Henner4746`.
     Er wurde am 2026-12-03 aus `app-release.apk` gelesen (`8340d8a0…dc87d`).
     Prüfe ihn am endgültigen Release-APK:
     ```
     apksigner verify --print-certs code-autofill-1.0.0.apk
     ```
     Die Zeile `Signer #1 certificate SHA-256 digest` muss genau mit dem Wert in der YAML-Datei übereinstimmen (Kleinbuchstaben, ohne Doppelpunkte).
   - **Wichtig:** Mit `AllowedAPKSigningKeys` veröffentlicht F-Droid nur dein APK, und nur wenn sein eigener Build Byte für Byte dazu passt.
     Passt er nicht, erscheint diese Version gar nicht. Prüfe das deshalb vorher selbst (Schritt A1).
   - Bewahre `~/.code-autofill/signing/release.jks` und das Passwort an zwei sicheren Orten auf (Backup).
     Ohne den Schlüssel kann niemand, der die App über F-Droid oder IzzyOnDroid installiert hat, jemals ein Update bekommen.

---

## A. F-Droid (offizielles Repo, über `fdroiddata`)

### Kurzfakten (recherchiert 2026-12-03)

- **Weg:** Merge Request an <https://gitlab.com/fdroid/fdroiddata> mit der Datei `metadata/click.henrik.codeautofill.yml`.
  Der andere Weg ist ein "Request for Packaging"-Issue unter <https://gitlab.com/fdroid/rfp/-/issues>.
  Dabei schreibt jemand anderes die Metadaten, das dauert meist deutlich länger. Als Autor ist der MR der bessere Weg.
- **Build-Server:** Debian trixie, Standard-JDK 21 (auch 25, 17, 11 vorhanden). Gradle wird über `gradlew-fdroid` geladen.
  Es liest `distributionUrl` aus `gradle-wrapper.properties` (9.6.0) und prüft die Prüfsumme gegen das gradle-transparency-log.
  **Gradle 9.6.0 ist dort eingetragen**, und `gradlew-fdroid` ordnet AGP 9.4 Gradle 9.6.0 zu.
  AGP 9.4.1 mit Gradle 9.6.0 sollte also bauen.
  Unsicherheit: Ein echter Test-Build auf dem Build-Server steht noch aus. Der CI-Lauf im MR zeigt es.
- **Scanner:** `gradle-wrapper.jar`, `gradlew` und `gradlew.bat` werden vor dem Build automatisch entfernt. Das ist erlaubt.
  Sonst liegen keine Binärdateien im Repo (keine jar, aar, so, apk).
  `companion/` und `extension/` sind reiner Quelltext.
- **AntiFeatures: keine.** Begründung (falls Reviewer fragen):
  - Die App verbindet sich nur mit dem selbst gehosteten, quelloffenen Companion (MIT, gleiches Repo) im eigenen LAN oder Tailnet.
    Es gibt keinen Dienst des Entwicklers und keine Drittanbieter-Server. Deshalb weder `TetheredNet` noch `NonFreeNet`.
  - Gmail und Outlook sind optionale Quellen des Companions, nicht der App. Die SMS-Funktion geht ganz ohne sie.
    Ein Reviewer könnte trotzdem `NonFreeNet` vorschlagen, weil die Mail-Funktion auf Microsoft Graph bzw. Gmail zugreift.
    Das wäre nur ein Hinweis-Label und kein Ausschluss. Wenn es verlangt wird, zustimmen.
  - Kein Tracking, keine Werbung, keine unfreien Abhängigkeiten (nur `androidx.autofill`), keine unfreien Assets.
- **Kategorien:** `Password & 2FA`, `Phone & SMS` (aus `config/categories.yml` in fdroiddata).
- **Updates:** `UpdateCheckMode: Tags ^v[0-9.]+$` plus `AutoUpdateMode: Version`.
  Neue Tags wie `v1.0.1` werden automatisch gebaut, wenn `versionCode` und `versionName` in `android/app/build.gradle.kts` erhöht wurden.
  Lege für jeden Release `fastlane/metadata/android/en-US/changelogs/<versionCode>.txt` an.
- **Dauer:** Für die Review neuer Apps gibt es keine offizielle Zahl, die Warteschlange ist lang. Rechne mit Wochen, oft Monaten.
  Nach dem Merge dauert es meist **24–48 h**, bis die App erscheint, weil das Signieren von Hand ausgelöst wird.
  Unsicher: Das hängt vom Build-Zyklus ab.

### A0. Voraussetzungen im eigenen Repo (vor dem MR)

1. Die Punkte aus Abschnitt 0 (Bilder, Signatur-Block) erledigen.
2. Tag `v1.0.0` setzen, und zwar auf genau den Commit, aus dem das Release-APK gebaut wird.
3. Das Release-APK **aus einem sauberen Checkout dieses Tags** bauen, ohne lokale Änderungen.
   Dann steht im APK der richtige Commit (`META-INF/version-control-info.textproto`).
   ```
   git clone https://github.com/Henner4746/code-autofill.git ca-release
   cd ca-release/android
   git checkout v1.0.0
   gradlew.bat assembleRelease
   ```
   Am besten baust du unter Linux (WSL) mit JDK 21, so wie F-Droid.
   Laut F-Droid-Doku machen Zeilenenden-Unterschiede zwischen Windows und Linux Builds manchmal nicht reproduzierbar.
4. Das APK als `code-autofill-1.0.0.apk` an das GitHub-Release `v1.0.0` hängen.

### A1. Reproduzierbarkeit lokal prüfen (dringend empfohlen)

Du brauchst Docker Desktop (oder WSL mit Docker).
Ohne diesen Test riskierst du, dass F-Droid Version 1.0.0 baut, aber nicht veröffentlicht.

```bash
# in WSL / Linux-Shell
git clone https://gitlab.com/fdroid/fdroidserver.git ~/fdroidserver
git clone --depth=1 https://gitlab.com/fdroid/fdroiddata.git ~/fdroiddata
cp /mnt/c/KI-Workstation/code-autofill/store/fdroid/click.henrik.codeautofill.yml ~/fdroiddata/metadata/

docker run --rm -itu vagrant --entrypoint /bin/bash \
  -v ~/fdroiddata:/build:z -v ~/fdroidserver:/home/vagrant/fdroidserver:Z \
  registry.gitlab.com/fdroid/fdroidserver:buildserver

# im Container:
. /etc/profile
export PATH="$fdroidserver:$PATH" PYTHONPATH="$fdroidserver"
export JAVA_HOME=$(java -XshowSettings:properties -version 2>&1 > /dev/null | grep 'java.home' | awk -F'=' '{print $2}' | tr -d ' ')
cd /build
fdroid readmeta
fdroid rewritemeta click.henrik.codeautofill
fdroid lint click.henrik.codeautofill
fdroid checkupdates --allow-dirty click.henrik.codeautofill
fdroid build -v -l click.henrik.codeautofill
```

Danach vergleichen:

```bash
pip install apksigcopier   # falls nicht vorhanden
curl -LO https://github.com/Henner4746/code-autofill/releases/download/v1.0.0/code-autofill-1.0.0.apk
apksigcopier compare code-autofill-1.0.0.apk --unsigned ~/fdroiddata/unsigned/click.henrik.codeautofill_1.apk && echo REPRODUCIBLE
```

- **Wenn `REPRODUCIBLE` erscheint:** Datei so lassen.
- **Wenn nicht:** Ursache suchen. Häufig sind es JDK-Version, Windows-Zeilenenden oder ein Build aus einem anderen Commit.
  F-Droid nennt außerdem `apksigner` ab build-tools 35 als Problemquelle. Unsicher ist, ob das auch für die Signatur durch AGP 9.4 gilt; der Vergleich oben zeigt es.
  Wenn du es nicht hinbekommst, entferne die Zeilen `Binaries:` und `AllowedAPKSigningKeys:`.
  Dann signiert F-Droid mit eigenem Schlüssel. **Nachteil:** Laut MR-Vorlage lässt sich das später nicht mehr umstellen.
  Nutzer können dann nicht zwischen F-Droid-, GitHub- und IzzyOnDroid-APK wechseln, ohne die App neu zu installieren.
  Schreib den Grund in den MR.

### A2. GitLab-Konto, Fork, Branch (machst du selbst)

1. Ein Konto auf <https://gitlab.com/users/sign_up> anlegen.
   Gibt GitLab beim CI eine Telefon- oder Kreditkartenprüfung vor, nichts eingeben. Laut MR-Vorlage reicht dann ein Hinweis im MR.
2. <https://gitlab.com/fdroid/fdroiddata> öffnen, oben rechts **Fork** wählen und unter deinem Namen anlegen.
   Der Fork muss **öffentlich** sein, und der Branch darf **nicht geschützt** sein.
3. Lokal:
   ```bash
   git clone https://gitlab.com/<DEIN-GITLAB-NAME>/fdroiddata.git
   cd fdroiddata
   git checkout -b click.henrik.codeautofill
   cp /c/KI-Workstation/code-autofill/store/fdroid/click.henrik.codeautofill.yml metadata/
   ```

### A3. Commit-Hash eintragen, committen, pushen

```bash
HASH=$(git ls-remote https://github.com/Henner4746/code-autofill.git 'refs/tags/v1.0.0^{}' | cut -f1)
[ -z "$HASH" ] && HASH=$(git ls-remote https://github.com/Henner4746/code-autofill.git refs/tags/v1.0.0 | cut -f1)
echo "$HASH"     # muss 40 Hex-Zeichen sein
sed -i "s/    commit: v1.0.0/    commit: $HASH/" metadata/click.henrik.codeautofill.yml
grep commit metadata/click.henrik.codeautofill.yml

git add metadata/click.henrik.codeautofill.yml
git commit -m "New app: Code Autofill"
git push -u origin click.henrik.codeautofill
```

Die Datei muss LF-Zeilenenden haben. Auf Windows vorher `git config core.autocrlf input` setzen oder in Git Bash arbeiten.

### A4. Merge Request öffnen

Auf GitLab in deinem Fork **Create merge request** wählen.
Ziel ist `fdroid/fdroiddata` auf dem Branch `master`.
Als Vorlage **Default** nehmen, den Inhalt der Vorlage behalten und die Platzhalter so füllen:

**Titel:** `New app: Code Autofill`

**Abstract (unter "Please introduce the functions …"):**

```
Code Autofill puts one-time codes (2FA/OTP) from SMS, Gmail and Outlook into the keyboard suggestion strip.
It forwards incoming SMS to a self-hosted, open-source companion service on the user's own PC (MIT, same repository, `companion/`).
It receives codes from the user's own mailboxes from that companion (long-poll over LAN or Tailscale).
Fresh codes go to the clipboard, so Gboard shows them as a suggestion chip.
It also shows a notification with a Copy action.
An optional Android Autofill service offers codes as inline keyboard suggestions.

There is no developer-run server, no account, no cloud.
The only network peer is the user's own companion, paired via a token (deep link codeautofill://pair?url=…&token=…).
Cleartext HTTP is allowed only because the companion runs on the user's LAN/tailnet.
Without the companion the app still offers codes from SMS received on the phone itself.

Dependencies: androidx.autofill only. No Google Play Services, no Firebase, no trackers.
Screenshots: see fastlane/metadata/android/en-US/images/phoneScreenshots in the upstream repo.
```

**Why (unter "Please elaborate why you wrote this app …"):**

```
Android's own SMS code autofill depends on Google Play Services and does not cover codes that arrive by e-mail or that are needed on a PC.
Code Autofill is fully self-hosted: one phone and one PC share codes in both directions without any third-party service.
SMS codes can be filled on the PC, and mail codes appear in the phone keyboard.
I am not aware of an app in F-Droid that combines SMS forwarding to a self-hosted companion with mail-code delivery and inline autofill suggestions.
```

**Checkliste:** Hake nur ab, was wirklich stimmt. Danach ergänzen:

```
Notes for reviewers:
- I am the upstream author (GitHub: Henner4746).
- Reproducible builds enabled: Binaries + AllowedAPKSigningKeys (cert CN=Code Autofill, O=Henner4746).
  Verified locally with `fdroid build` + `apksigcopier compare`: <YES/NO – fill in>.
- AntiFeatures: none. The app only talks to the user's own self-hosted FOSS companion.
  Gmail/Outlook are optional sources of the companion, not of the app.
- Quality point 6: the repository went public on 2026-12-03. <If opened before 2027-03: say so honestly; mention any users/feedback if available.>
- targetSdk is intentionally 36: Android 17 holds OTP SMS for apps targeting 37.
- Generative AI: <describe truthfully how AI tools were used and that you reviewed and tested the code>.
```

Die Zeile `Closes rfp#<RFP issue number>` löschen, weil es kein RFP-Issue gibt. `/label ~"New App"` stehen lassen.

### A5. Nach dem Öffnen

- Die CI-Pipelines (fdroid lint, build, checkupdates, issuebot) müssen grün sein.
  Warnungen im Reports-Tab beheben oder erklären.
- Auf Rückfragen der Reviewer schnell antworten. Nur rebasen, wenn es Konflikte gibt.
- Nach dem Merge erscheint die App meist nach 24–48 h unter `https://f-droid.org/packages/click.henrik.codeautofill/`.

---

## B. IzzyOnDroid

### Kurzfakten (recherchiert 2026-12-03)

- **Weg:** Ein Issue im Repo `repodata` auf **Codeberg**: <https://codeberg.org/IzzyOnDroid/repodata/issues>
  Vorlage **"App Inclusion Request"**, Titel `[AppRequest] Code Autofill`. Dafür brauchst du ein Codeberg-Konto (legst du selbst an).
  Der alte Tracker auf GitLab wird nicht mehr genutzt.
- **IzzyOnDroid baut nicht selbst.** Es lädt dein signiertes APK aus den GitHub-Releases.
  Anfragen ohne APK im Release werden nicht aufgenommen.
  Unabhängige Builder (rbtlog) prüfen danach die Reproduzierbarkeit und zeigen ein Schild-Symbol. Das ist keine Pflicht.
- **Anforderungen** (App Inclusion Policy):
  - FOSS-Lizenz, Quellcode öffentlich. MIT passt.
  - Fastlane-Metadaten im Repo mit Kurzbeschreibung, Beschreibung, **Icon** und **Screenshots**. Icon und Screenshots liegen jetzt im Arbeitsverzeichnis und müssen noch committet werden (Abschnitt 0, Punkt 3).
  - APK **mit einem Release-Schlüssel des Entwicklers signiert**, ohne `debuggable` oder `testOnly`.
  - APK höchstens 30 MB. Das Release-APK hat etwa 0,1 MB.
  - Keine Tracker oder Werbung. Der LibraryScanner wird nur `androidx` finden.
  - `usesCleartextTraffic` möglichst vermeiden. Falls nötig, wird eine Network Security Config empfohlen.
    Die App nutzt eine (`network_security_config.xml`), erlaubt darin aber Klartext global.
    Rechne mit einer Rückfrage und erkläre den Grund (Companion im eigenen LAN).
  - Tags müssen zu versionName oder versionCode passen (`v1.0.0` ↔ `1.0.0`, passt).
  - **KI-Regel:** siehe Abschnitt 0, Punkt 2. Das ist der wahrscheinlichste Ablehnungsgrund.
- Im Repo bleiben bis zu 3 Versionen. Updates kommen automatisch, sobald ein neues Release mit APK erscheint und der Schlüssel gleich bleibt.

### B1. Text für das Anfrageformular (Feld für Feld)

**Guidelines (Checkboxen):** Nur ankreuzen, was stimmt. Die Fastlane-Box erst ankreuzen, wenn Icon und Screenshots im Repo sind.

**Link to the source code:**
```
https://github.com/Henner4746/code-autofill
```

**Link to app in another app store:** leer lassen. Erst nach Aufnahme bei F-Droid den F-Droid-Link eintragen.

**License used:**
```
MIT
```

**Categories:** `Security`, `Phone & SMS`

**Summary:**
```
Puts 2FA/OTP codes from SMS, Gmail and Outlook into the keyboard suggestion strip, via a self-hosted open-source companion on your own PC. No cloud, no account, no trackers.
```

**Description:**
```
Code Autofill forwards incoming SMS to a self-hosted, open-source companion service on the user's own Windows PC.
The companion (MIT, same repository, folder companion/) extracts the code and can fill it in Chrome.
In the other direction, the app receives codes from the user's own Gmail/Outlook mailboxes through the companion (long-poll over LAN or Tailscale).

On the phone, a fresh code is copied to the clipboard so Gboard shows it as a suggestion chip.
A notification with a "Copy" action is shown.
An optional Android Autofill service offers codes as inline keyboard suggestions.
Without the companion, the app still offers codes from SMS received on the phone.

Privacy: the only network peer is the user's own companion, paired with a random token.
Codes are kept in memory only and expire after 10 minutes.
Dependencies: androidx.autofill only. No Google Play Services, no Firebase, no analytics.

Permissions: RECEIVE_SMS (read code SMS), INTERNET/ACCESS_NETWORK_STATE (talk to own PC), POST_NOTIFICATIONS, FOREGROUND_SERVICE_SPECIAL_USE (keep the connection to the own PC open for mail codes), RECEIVE_BOOT_COMPLETED, REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, optional AutofillService.
Cleartext HTTP is permitted via network security config because the companion runs on the user's LAN/tailnet; Tailscale is recommended outside the home network.

Signed APKs are attached to GitHub releases (tag vX.Y.Z), signed with the developer release key (cert CN=Code Autofill, O=Henner4746, SHA-256 8340d8a06e699c7bae96b2b749b75f02560ce2c5d91a1ced2c80b2ddf83dc87d).
```

**Build instructions:**
```
git clone https://github.com/Henner4746/code-autofill.git
cd code-autofill/android
git checkout v1.0.0
./gradlew assembleRelease
# JDK 17+ (tested target: JDK 21), Android SDK 36. Output: app/build/outputs/apk/release/ (unsigned unless ~/.code-autofill/signing/keystore.properties exists)
```

**AI Assistance Level / AI Tool(s) / What did the tools help with:**
Diese Felder füllst **du selbst und wahrheitsgemäß** aus.
Die Auswahl reicht von "None" bis "Dominant – Most code or content was AI-generated".
Nenne die Werkzeuge konkret (z. B. Claude Code, Codex) und beschreibe ehrlich, wofür sie genutzt wurden.
Die beiden Checkboxen "reviewed and edited all AI-generated outputs" und "ran manual tests and manually verified all changes" nur ankreuzen, wenn das stimmt.

**Further Notices:**
```
I am the developer. targetSdk is intentionally 36 (Android 17 holds OTP SMS for apps targeting 37).
The app is only useful together with the self-hosted companion from the same repository; there is no developer-run service.
```

---

## Quellen (abgerufen 2026-12-03)

- F-Droid Inclusion Policy (Qualitätspunkt 6, unfreie Abhängigkeiten): <https://f-droid.org/en/docs/Inclusion_Policy/>
- F-Droid Anti-Features: <https://f-droid.org/en/docs/Anti-Features/>
- F-Droid Quick Start Guide (Fork, Container, Befehle, 24–48 h nach Merge): <https://f-droid.org/en/docs/Submitting_to_F-Droid_Quick_Start_Guide/>
- F-Droid Build Metadata Reference (UpdateCheckMode, AutoUpdateMode, Binaries, AllowedAPKSigningKeys): <https://f-droid.org/en/docs/Build_Metadata_Reference/>
- F-Droid Reproducible Builds (apksigner ab 35, Windows-Zeilenenden, JDKs auf dem Build-Server): <https://f-droid.org/en/docs/Reproducible_Builds/>
- fdroiddata MR-Vorlage (voller Commit-Hash, Reproducible Builds, öffentlicher Fork): <https://gitlab.com/fdroid/fdroiddata/-/blob/master/.gitlab/merge_request_templates/Default.md>
- fdroiddata Kategorien: <https://gitlab.com/fdroid/fdroiddata/-/blob/master/config/categories.yml>
- Build-Server-Image (Debian trixie, default-jdk-headless): <https://gitlab.com/fdroid/fdroidserver/-/tree/master/buildserver>
- gradlew-fdroid (AGP 9.4 → Gradle 9.6.0): <https://gitlab.com/fdroid/gradlew-fdroid/-/blob/main/gradlew.py>
- Gradle-Prüfsummen (enthält 9.6.0): <https://gitlab.com/fdroid/gradle-transparency-log/-/blob/master/checksums.json>
- F-Droid-Diskussion zu KI: <https://gitlab.com/fdroid/admin/-/issues/641>, <https://gitlab.com/fdroid/admin/-/issues/699>
- IzzyOnDroid App Inclusion Policy (Release-Schlüssel, 30 MB, Fastlane, KI-Regel): <https://izzyondroid.org/docs/general/AppInclusionPolicy/>
- IzzyOnDroid Repo-Info (APKs aus Releases, Scanner, rbtlog): <https://apt.izzysoft.de/fdroid/index/info>
- IzzyOnDroid Anfragen (Codeberg, Vorlage mit KI-Feldern): <https://codeberg.org/IzzyOnDroid/repodata/issues>
- IzzyOnDroid Hinweise zur Prüfung neuer Apps: <https://izzyondroid.org/contributing/NewAppInclusions/>
