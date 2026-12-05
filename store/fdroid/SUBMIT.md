# Codehop bei F-Droid und IzzyOnDroid einreichen

Stand: 2026-12-03, aktualisiert 2026-12-04 für Version 1.2.0 (versionCode 3) und den neuen Namen **Codehop** (früher Code Autofill),
zuletzt für Version 2.0.0 (versionCode 4) mit der nativen Rust-Bibliothek (Abschnitt 0, Punkt 8) und dem Updater der GitHub-APK, den der F-Droid-Build abschaltet (Punkt 9).
Paket-ID, Dateiname der YAML-Datei und Signaturschlüssel bleiben unverändert (`click.henrik.codeautofill`).
Diese Anleitung beschreibt die Schritte, die der Maintainer selbst ausführt.
Konten anlegen, Formulare abschicken und Merge Requests öffnen erledigt nur der Maintainer.
Die Texte zum Einfügen stehen auf Englisch, weil beide Projekte englischsprachig arbeiten.

Dateien in diesem Ordner:

| Datei | Zweck |
|---|---|
| `click.henrik.codeautofill.yml` | Build-Metadaten für das Repo `fdroiddata`. Kommt dort nach `metadata/click.henrik.codeautofill.yml`. **Entwurf:** Die Kommentarzeilen am Anfang vor dem Kopieren entfernen. Enthält Builds für 1.0.0 und 1.2.0; der Tag `v1.2.0` entsteht erst mit dem Release. `CurrentVersion` steht schon auf 2.0.0 (versionCode 4), ein Eintrag für 2.0.0 unter `Builds` fehlt noch: Er braucht die Rust-Schritte aus Abschnitt 0, Punkt 8, und wird erst eingetragen, wenn er mit `fdroid build` geprüft ist. Der Stand für 1.0.0 wurde mit `fdroid readmeta`, `fdroid lint` und `fdroid rewritemeta` (fdroidserver 2.4.6) geprüft: keine Fehler, keine Änderungen. Für 1.2.0 diese Prüfung wiederholen (Schritt A1). |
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
   Wenn der Code von Codehop ganz oder größtenteils von KI-Werkzeugen geschrieben wurde, wird die Anfrage sehr wahrscheinlich abgelehnt.
   **Empfehlung:** Die Felder ehrlich ausfüllen oder IzzyOnDroid auslassen. Niemals untertreiben.
   F-Droid hat (Stand 2026-12-03) keine solche Regel. Es gibt aber offene Diskussionen über ein AntiFeature für KI und eine Übergangsrichtlinie (gitlab.com/fdroid/admin Issues 641 und 699).

3. **Fastlane-Bilder: vorhanden und committet.**
   `fastlane/metadata/android/{en-US,de-DE}/images/` enthält `icon.png` (512×512, mit Alpha), `featureGraphic.png` (1024×500, ohne Alpha)
   und `phoneScreenshots/1.png`–`4.png` (1080×1920, ohne Alpha). `icon.png` ist wichtig: Das App-Icon ist ein adaptives Icon aus Vektor-Drawables
   (`mipmap-anydpi-v26/ic_launcher.xml`), daraus kann F-Droid kein PNG ziehen.
   Die App ist auf Englisch und Deutsch verfügbar, die englischen Screenshots passen also zur Oberfläche.
   Launcher-Icon und Store-Icon basieren beide auf `assets/logo.svg`.
   Offen: Die Screenshots sind gerenderte Mockups, keine echten Bildschirmfotos.
   IzzyOnDroid verlangt Icon und Screenshots. Die F-Droid-Vorlage verlangt Titel und Beschreibung und empfiehlt Bilder dringend.
   Grenzen: `title.txt` höchstens 30 Zeichen (aktuell `Codehop: 2FA Code Autofill`, 26 Zeichen),
   `short_description.txt` höchstens 80 Zeichen (aktuell 79 auf Englisch, 80 auf Deutsch),
   `full_description.txt` höchstens 4000 Zeichen (aktuell etwa 3700 bzw. 3910),
   `changelogs/<versionCode>.txt` höchstens 500 Zeichen (`3.txt` aktuell etwa 495 bzw. 475).
   `node scripts/check-versions.js` prüft, dass das höchste Changelog zur versionCode passt.

4. **Signatur-Block: im Tag `v1.0.0` enthalten.**
   Seit Commit `baf212f` signiert `android/app/build.gradle.kts` Release-Builds nur noch, wenn `~/.code-autofill/signing/keystore.properties`
   (oder die Datei aus `-PsigningProps=<Pfad>`) existiert. Ohne diese Datei wird unsigniert gebaut. So braucht es F-Droid.
   Der Tag `v1.0.0` zeigt auf `0193f33`, der diese Änderung enthält. Ein `prebuild` ist deshalb nicht nötig.
   IzzyOnDroid lehnt debug-signierte APKs ab. Das Release-APK muss mit dem Release-Schlüssel signiert sein.

5. **Den Commit-Hash eintragen.**
   Die F-Droid-Vorlage verlangt: "The `commit` field should be the full hash. Please don't use tag or branch in commit."
   Die Datei enthält noch `commit: v1.0.0`. Der Tag existiert inzwischen und zeigt auf
   `0193f33852a6f3f854da71625b2c486c3c072ee9`. Direkt vor dem MR den Hash eintragen und noch einmal prüfen (siehe A3).

6. **Name des Release-APKs und Signaturschlüssel müssen passen (Reproducible Builds).**
   - `Binaries:` erwartet das Asset `code-autofill-1.0.0.apk` im GitHub-Release `v1.0.0`, also
     `https://github.com/Henner4746/code-autofill/releases/download/v1.0.0/code-autofill-1.0.0.apk`.
     Ab 1.2.0 heißen die Assets `codehop-<version>.apk` (gebaut von `.github/workflows/release.yml`).
     Die Zeile `Binaries:` erwartet deshalb `codehop-%v.apk`; der Build 1.0.0 setzt mit `binary:` seine eigene URL.
     Wenn ein Asset anders heißt, passe die Zeile `Binaries:` an. `%v` steht für die versionName.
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

7. **Neu ab 1.2.0: direkte Anmeldung bei Google und Microsoft.**
   - Die App liest Gmail (Gmail-API, `gmail.readonly`) und Outlook.com (Microsoft Graph, `Mail.Read`) selbst, wenn sich der Nutzer anmeldet.
     Das sind unfreie Netzdienste. F-Droid wird dafür sehr wahrscheinlich das AntiFeature `NonFreeNet` verlangen.
     Die YAML-Datei trägt es deshalb schon selbst ein (`AntiFeatures: NonFreeNet:` mit kurzer Begründung); das ist ehrlicher, als auf die Rückfrage zu warten.
     Unsicher: ob die Reviewer es auch dann verlangen, wenn die Anmeldung optional ist. Die Anti-Features-Seite (Quellen) vor dem MR lesen.
   - Neue Abhängigkeiten: AppAuth (`net.openid:appauth`, Apache-2.0) und `androidx.browser`. Beide sind frei; Google-Play-Dienste werden weiterhin nicht verwendet.
   - Die öffentlichen Client-IDs stehen ab 1.2.0 in `Config.kt` (Google-Projekt „Codehop“, Entra-App „Codehop“).
     **Achtung:** Der Google-Android-Client ist an den Release-Signaturschlüssel gebunden. Ein APK, das F-Droid mit eigenem Schlüssel signiert,
     kann sich deshalb nicht mit diesem Client bei Google anmelden. Mit `AllowedAPKSigningKeys` (Reproducible Builds) veröffentlicht F-Droid
     dein signiertes APK, dann passt es. Fällt Reproducible Builds weg, braucht es für F-Droid einen zweiten Android-Client mit dem F-Droid-Schlüssel.
   - Google hat die App für `gmail.readonly` (eingeschränkter Bereich) noch nicht überprüft. Bis dahin zeigt Google eine Warnung und begrenzt die Zahl der Konten.

8. **Neu ab 2.0.0: native Bibliothek aus Rust.**
   Die Logik der App (Code-Erkennung, Absenderprüfung, Mail- und PC-Clients, Abfrageschleifen) steckt ab 2.0.0 in
   `libcodehop_android.so`, gebaut aus `rust/crates/codehop-android` und `rust/crates/codehop-core`.
   Gradle baut sie selbst (Task `cargoNdkBuild`, Aufruf von `cargo ndk` aus dem `PATH`) für `arm64-v8a`, `armeabi-v7a` und `x86_64`.
   Der Build-Server braucht deshalb zusätzlich:
   - Rust **1.95.0** (rustup) mit den Zielen `aarch64-linux-android`, `armv7-linux-androideabi`, `x86_64-linux-android`,
   - cargo-ndk **4.1.2** (`cargo install cargo-ndk --version 4.1.2 --locked`),
   - das NDK **28.2.13676358** (in `android/app/build.gradle.kts` als `ndkVersion` festgelegt; in der YAML-Datei das Feld `ndk:`).
   Gebaut wird mit `--locked` aus `rust/Cargo.lock`. Rust-Crates lädt `cargo` von crates.io.
   Entwurf für den Build-Eintrag, **noch nicht mit fdroidserver geprüft** (Version des rustup-srclibs aus `fdroiddata/srclibs/rustup.yml` nehmen;
   prüfen, ob `cargo` im `PATH` des Gradle-Aufrufs liegt, sonst den Pfad wie in anderen fdroiddata-Rezepten mit Rust setzen):
   ```yaml
     - versionName: 2.0.0
       versionCode: 4
       commit: v2.0.0
       subdir: android/app
       srclibs:
         - rustup@<Version>
       prebuild:
         - $$rustup$$/rustup-init.sh -y --default-toolchain 1.95.0 --profile minimal --target aarch64-linux-android,armv7-linux-androideabi,x86_64-linux-android
         - $HOME/.cargo/bin/cargo install cargo-ndk --version 4.1.2 --locked
       gradle:
         - yes
       gradleprops:
         - codehop.updater=false
       ndk: 28.2.13676358
   ```
   (`gradleprops` siehe Punkt 9.)
   Reproduzierbar ist die Bibliothek nur mit diesen Versionen, demselben `Cargo.lock` und derselben Betriebssystemfamilie
   (Linux für das Release und für F-Droid). Eingebettete Quellpfade werden auf feste Präfixe gekürzt
   (Details: `rust/crates/codehop-android/README.md`).
   Die Kotlin-Bindings (UniFFI) sind committet; zur Laufzeit nutzen sie JNA 5.19.1 (`net.java.dev.jna:jna`, LGPL-2.1 oder Apache-2.0).
   **Unsicher:** Das JNA-AAR von Maven Central enthält vorgebaute `libjnidispatch.so`. Ob der F-Droid-Scanner das akzeptiert
   oder einen Bau aus dem Quelltext verlangt, zeigt erst die CI im MR.
   Außerdem liegt im Repo jetzt eine vorgebaute Datei außerhalb der App: `extension/wasm/codehop_wasm_bg.wasm` (WebAssembly der Chrome-Erweiterung,
   reproduzierbar aus `rust/crates/codehop-wasm`). Meldet der Scanner sie, im Build-Eintrag `scandelete: [extension/wasm]` ergänzen;
   die App braucht den Ordner nicht.
   Das Release-APK wird mit drei ABIs größer: etwa 4,5 MB statt etwa 0,9 MB (1.2.0).

9. **Neu ab 2.0.0: Updater für die APK von GitHub – im F-Droid-Build abschalten.**
   Die App sucht ab 2.0.0 selbst nach Updates auf GitHub (`api.github.com`), lädt eine neuere, signierte APK
   und installiert sie nach einem Tippen über den PackageInstaller (Berechtigung `REQUEST_INSTALL_PACKAGES`).
   F-Droid erlaubt keine Apps, die sich an F-Droid vorbei aktualisieren. Deshalb gibt es die Gradle-Eigenschaft
   `codehop.updater` (Standard `true`). Mit `-Pcodehop.updater=false`, im Rezept als
   ```yaml
       gradleprops:
         - codehop.updater=false
   ```
   enthält das APK weder die Berechtigung `REQUEST_INSTALL_PACKAGES` noch den Update-Job, die Installationsseite
   oder den Abschnitt **Updates** unter **Erweitert** (`BuildConfig.UPDATER = false`, das Manifest
   `android/app/src/updater/AndroidManifest.xml` wird nicht eingebunden). Zusätzlich schaltet die App den Updater zur
   Laufzeit ab, wenn sie nicht mit dem Release-Zertifikat signiert ist (`8340d8a0…dc87d`, siehe Punkt 6) oder
   debugfähig ist; ein von F-Droid selbst signiertes APK sucht also auch ohne die Eigenschaft nie nach Updates.
   **Wichtig, Konflikt mit Reproducible Builds:** Mit `AllowedAPKSigningKeys` veröffentlicht F-Droid nur dann dein
   signiertes APK, wenn sein eigener Build Byte für Byte dazu passt. Das GitHub-APK wird mit Updater gebaut, der
   F-Droid-Build mit `codehop.updater=false` ohne. Die beiden APKs unterscheiden sich, die Prüfung schlägt fehl und
   diese Version erscheint bei F-Droid nicht. Es gibt zwei saubere Wege:
   - **F-Droid signiert selbst:** `AllowedAPKSigningKeys` (und `Binaries:`) aus der YAML-Datei entfernen und
     `codehop.updater=false` setzen. Nachteil: F-Droid-Nutzer haben einen anderen Signaturschlüssel, ein Wechsel
     zwischen F-Droid- und GitHub-APK geht nur mit Deinstallation, und die Google-Anmeldung braucht einen zweiten
     Android-Client (Punkt 7).
   - **Reproducible Builds behalten:** dann darf das Rezept `codehop.updater=false` **nicht** setzen, und
     F-Droid-Nutzer bekommen dasselbe APK mit Updater. Das widerspricht der F-Droid-Regel oben und müsste im MR
     offen angesprochen werden; eine Lösung wäre, dass die App den Updater abschaltet, wenn ein F-Droid-Client
     sie installiert hat (`getInstallSourceInfo`). Das ist **nicht** umgesetzt.
   Vor dem MR entscheiden. Unabhängig davon prüft `fdroid build` mit `codehop.updater=false`, dass der Build ohne
   Updater gelingt (lokal geprüft: das zusammengeführte Manifest enthält dann keine Update-Bestandteile).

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
  Sonst liegen keine jar-, aar-, so- oder apk-Dateien im Repo. Ausnahme ist das WebAssembly-Modul der Erweiterung in `extension/wasm/`
  (siehe Abschnitt 0, Punkt 8). `rust/` ist reiner Quelltext.
- **AntiFeatures:** Die YAML-Datei trägt `NonFreeNet` ein (Abschnitt 0, Punkt 7). Die folgende Begründung stammt aus der Zeit vor 1.2.0, als die App nur mit dem Companion sprach:
  - Die App verbindet sich nur mit dem selbst gehosteten, quelloffenen Companion (MIT, gleiches Repo) im eigenen LAN oder Tailnet.
    Es gibt keinen Dienst des Entwicklers und keine Drittanbieter-Server. Deshalb weder `TetheredNet` noch `NonFreeNet`.
  - Gmail und Outlook sind optionale Quellen des Companions, nicht der App. Die SMS-Funktion geht ganz ohne sie.
    Ein Reviewer könnte trotzdem `NonFreeNet` vorschlagen, weil die Mail-Funktion auf Microsoft Graph bzw. Gmail zugreift.
    Das wäre nur ein Hinweis-Label und kein Ausschluss. Wenn es verlangt wird, zustimmen.
  - Kein Tracking, keine Werbung, keine unfreien Abhängigkeiten (`androidx.autofill`, `androidx.browser`, AppAuth, JNA), keine unfreien Assets.
- **Kategorien:** `Password & 2FA`, `Phone & SMS` (aus `config/categories.yml` in fdroiddata).
- **Updates:** `UpdateCheckMode: Tags ^v[0-9.]+$` plus `AutoUpdateMode: Version`.
  Neue Tags wie `v1.0.1` werden automatisch gebaut, wenn `versionCode` und `versionName` in `android/app/build.gradle.kts` erhöht wurden.
  Lege für jeden Release `fastlane/metadata/android/en-US/changelogs/<versionCode>.txt` an.
- **Dauer:** Für die Review neuer Apps gibt es keine offizielle Zahl, die Warteschlange ist lang. Rechne mit Wochen, oft Monaten.
  Nach dem Merge dauert es meist **24–48 h**, bis die App erscheint, weil das Signieren von Hand ausgelöst wird.
  Unsicher: Das hängt vom Build-Zyklus ab.

### A0. Voraussetzungen im eigenen Repo (vor dem MR)

1. Abschnitt 0, Punkte 3 und 4 (Bilder, Signatur-Block): erledigt.
2. Tag `v1.0.0`: gesetzt auf `0193f33`, den Commit, aus dem das Release-APK gebaut werden soll.
3. Das Release-APK **aus einem sauberen Checkout dieses Tags** bauen, ohne lokale Änderungen.
   Dann steht im APK der richtige Commit (`META-INF/version-control-info.textproto`).
   ```
   git clone https://github.com/Henner4746/code-autofill.git ca-release
   cd ca-release/android
   git checkout v1.0.0
   gradlew.bat assembleRelease
   ```
   Am besten baust du unter Linux (WSL) mit JDK 21, so wie F-Droid. Ab 2.0.0 gehört dazu Rust 1.95.0 mit cargo-ndk 4.1.2 und dem NDK 28.2.13676358
   (Abschnitt 0, Punkt 8); die native Bibliothek ist nur unter Linux mit dem Release-Build identisch.
   Laut F-Droid-Doku machen Zeilenenden-Unterschiede zwischen Windows und Linux Builds manchmal nicht reproduzierbar.
4. Das APK als `code-autofill-1.0.0.apk` an das GitHub-Release `v1.0.0` hängen (erledigt; ob es aus einem sauberen Checkout gebaut wurde, zeigt erst Schritt A1).

### A1. Reproduzierbarkeit lokal prüfen (dringend empfohlen)

Du brauchst Docker Desktop (oder WSL mit Docker).
Ohne diesen Test riskierst du, dass F-Droid eine Version baut, aber nicht veröffentlicht.
Die Befehle unten verwenden 2.0.0 (versionCode 4). Für eine andere Version Tag, Asset-Name und versionCode anpassen.
Der Build-Eintrag für 2.0.0 muss dafür in der YAML-Datei stehen (Entwurf in Abschnitt 0, Punkt 8).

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
curl -LO https://github.com/Henner4746/code-autofill/releases/download/v2.0.0/codehop-2.0.0.apk
apksigcopier compare codehop-2.0.0.apk --unsigned ~/fdroiddata/unsigned/click.henrik.codeautofill_4.apk && echo REPRODUCIBLE
```

- **Wenn `REPRODUCIBLE` erscheint:** Datei so lassen.
- **Wenn nicht:** Ursache suchen. Häufig sind es JDK-Version, Windows-Zeilenenden oder ein Build aus einem anderen Commit;
  ab 2.0.0 auch eine andere Rust-, cargo-ndk- oder NDK-Version (der Unterschied liegt dann in `lib/*/libcodehop_android.so`).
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
sed -i '/^#/d' metadata/click.henrik.codeautofill.yml   # Entwurfs-Kommentare entfernen
for TAG in v1.0.0 v1.2.0 v2.0.0; do
  HASH=$(git ls-remote https://github.com/Henner4746/code-autofill.git "refs/tags/$TAG^{}" | cut -f1)
  [ -z "$HASH" ] && HASH=$(git ls-remote https://github.com/Henner4746/code-autofill.git "refs/tags/$TAG" | cut -f1)
  echo "$TAG $HASH"     # muss 40 Hex-Zeichen sein
  sed -i "s/    commit: $TAG\$/    commit: $HASH/" metadata/click.henrik.codeautofill.yml
done
grep commit metadata/click.henrik.codeautofill.yml

git add metadata/click.henrik.codeautofill.yml
git commit -m "New app: Codehop"
git push -u origin click.henrik.codeautofill
```

Die Datei muss LF-Zeilenenden haben. Auf Windows vorher `git config core.autocrlf input` setzen oder in Git Bash arbeiten.

### A4. Merge Request öffnen

Auf GitLab in deinem Fork **Create merge request** wählen.
Ziel ist `fdroid/fdroiddata` auf dem Branch `master`.
Als Vorlage **Default** nehmen, den Inhalt der Vorlage behalten und die Platzhalter so füllen:

**Titel:** `New app: Codehop`

**Abstract (unter "Please introduce the functions …"):**

```
Codehop (formerly Code Autofill) puts one-time codes (2FA/OTP) from SMS, Gmail and Outlook into the keyboard suggestion strip.
It recognizes codes in incoming SMS on the phone.
Optionally, the user signs in with Google or Microsoft (OAuth 2.0 + PKCE via AppAuth in the browser); the app then reads Gmail (gmail.readonly) or Outlook.com (Microsoft Graph, Mail.Read) directly and read-only.
Optionally, it pairs with a self-hosted, open-source companion on the user's own Windows PC (MIT, same repository, `rust/crates/codehop-companion`) to get SMS codes into Chrome on the PC.
Since 2.0.0 the app's logic is a native Rust library (`rust/crates/codehop-android`, built from source by Gradle with cargo-ndk) called through UniFFI bindings and JNA.
Fresh codes go to the clipboard, so Gboard shows them as a suggestion chip.
It also shows a notification with a Copy action.
An optional Android Autofill service offers codes as inline keyboard suggestions.

There is no developer-run server and no Codehop account.
Network peers: Google and Microsoft APIs (only after the user signs in), and the user's own companion, paired via a token (deep link codeautofill://pair?url=…&token=…, restricted to local, private and Tailscale addresses, confirmed by the user).
Cleartext HTTP is allowed only for the companion on the user's LAN/tailnet.
The public OAuth client IDs are in the source. Google's verification for gmail.readonly is pending, so Google shows an unverified-app warning; users can also enter their own client ID under Advanced.

Dependencies: androidx.autofill, androidx.browser, AppAuth (Apache-2.0), JNA (LGPL-2.1 or Apache-2.0); Rust crates from crates.io, pinned in rust/Cargo.lock. No Google Play Services, no Firebase, no trackers.
Screenshots: see fastlane/metadata/android/en-US/images/phoneScreenshots in the upstream repo.
```

**Why (unter "Please elaborate why you wrote this app …"):**

```
Android's own SMS code autofill depends on Google Play Services and does not cover codes that arrive by e-mail or that are needed on a PC.
Codehop needs no developer-run service: the app reads mail directly from the user's provider, and an optional self-hosted companion lets one phone and one PC share codes in both directions.
SMS codes can be filled on the PC, and mail codes appear in the phone keyboard.
I am not aware of an app in F-Droid that combines on-device SMS and mail code detection with inline autofill suggestions and an optional self-hosted PC companion.
```

**Checkliste:** Hake nur ab, was wirklich stimmt. Danach ergänzen:

```
Notes for reviewers:
- I am the upstream author (GitHub: Henner4746).
- Reproducible builds enabled: Binaries + AllowedAPKSigningKeys (cert CN=Code Autofill, O=Henner4746).
  Verified locally with `fdroid build` + `apksigcopier compare`: <YES/NO – fill in>.
- AntiFeatures: NonFreeNet declared, because the optional direct sign-in reads mail from Gmail and Microsoft Graph.
  Without sign-in, the app talks only to the user's own self-hosted FOSS companion.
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
  Vorlage **"App Inclusion Request"**, Titel `[AppRequest] Codehop`. Dafür brauchst du ein Codeberg-Konto (legst du selbst an).
  Der alte Tracker auf GitLab wird nicht mehr genutzt.
- **IzzyOnDroid baut nicht selbst.** Es lädt dein signiertes APK aus den GitHub-Releases.
  Anfragen ohne APK im Release werden nicht aufgenommen.
  Unabhängige Builder (rbtlog) prüfen danach die Reproduzierbarkeit und zeigen ein Schild-Symbol. Das ist keine Pflicht.
- **Anforderungen** (App Inclusion Policy):
  - FOSS-Lizenz, Quellcode öffentlich. MIT passt.
  - Fastlane-Metadaten im Repo mit Kurzbeschreibung, Beschreibung, **Icon** und **Screenshots**. Icon und Screenshots sind im Repo (Abschnitt 0, Punkt 3).
  - APK **mit einem Release-Schlüssel des Entwicklers signiert**, ohne `debuggable` oder `testOnly`.
  - APK höchstens 30 MB. Das Release-APK hat ab 2.0.0 etwa 4,5 MB (native Bibliothek für drei ABIs).
  - Keine Tracker oder Werbung. Der LibraryScanner sollte nur `androidx`, AppAuth und JNA finden.
  - `usesCleartextTraffic` möglichst vermeiden. Falls nötig, wird eine Network Security Config empfohlen.
    Die App nutzt eine (`network_security_config.xml`), erlaubt darin aber Klartext global.
    Rechne mit einer Rückfrage und erkläre den Grund (Companion im eigenen LAN).
  - Tags müssen zu versionName oder versionCode passen (`v2.0.0` und `2.0.0`, passt).
  - **KI-Regel:** siehe Abschnitt 0, Punkt 2. Das ist der wahrscheinlichste Ablehnungsgrund.
- Im Repo bleiben bis zu 3 Versionen. Updates kommen automatisch, sobald ein neues Release mit APK erscheint und der Schlüssel gleich bleibt.

### B1. Text für das Anfrageformular (Feld für Feld)

**Guidelines (Checkboxen):** Nur ankreuzen, was stimmt. Icon und Screenshots sind im Repo, die Fastlane-Box trifft also zu.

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
Puts 2FA/OTP codes from SMS, Gmail and Outlook into the keyboard suggestion strip. Reads mail directly after sign-in; optional self-hosted PC companion. No developer server, no trackers.
```

**Description:**
```
Codehop (formerly Code Autofill) recognizes one-time codes in incoming SMS on the phone.
After the user signs in with Google or Microsoft (OAuth 2.0 + PKCE via AppAuth), it also reads Gmail and Outlook.com directly, read-only (gmail.readonly, Mail.Read).
Optionally, it pairs with a self-hosted, open-source companion on the user's own Windows PC (MIT, same repository, rust/crates/codehop-companion), which fills SMS codes in Chrome and can deliver mail codes back to the phone.

On the phone, a fresh code is copied to the clipboard so Gboard shows it as a suggestion chip.
A notification with a "Copy" action is shown.
An optional Android Autofill service offers codes as inline keyboard suggestions.

Privacy: no developer-run server. Network peers are Google and Microsoft (only after sign-in) and the user's own companion, paired with a random token.
Sign-in tokens are encrypted with an Android Keystore key. Codes are kept in memory only and expire after 10 minutes.
Dependencies: androidx.autofill, androidx.browser, AppAuth, JNA. The app's logic is a native Rust library built from the same repository. No Google Play Services, no Firebase, no analytics.
The public OAuth client IDs are included. Google's verification for gmail.readonly is pending; users can also enter their own client ID under Advanced or use the companion.

Permissions: RECEIVE_SMS (read code SMS), INTERNET/ACCESS_NETWORK_STATE (mail APIs, own PC), POST_NOTIFICATIONS, FOREGROUND_SERVICE_SPECIAL_USE (keep mail checks and the optional PC connection running), RECEIVE_BOOT_COMPLETED, REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, optional AutofillService.
Cleartext HTTP is permitted via network security config because the companion runs on the user's LAN/tailnet; Tailscale is recommended outside the home network.

Signed APKs are attached to GitHub releases (tag vX.Y.Z), signed with the developer release key (cert CN=Code Autofill, O=Henner4746, SHA-256 8340d8a06e699c7bae96b2b749b75f02560ce2c5d91a1ced2c80b2ddf83dc87d).
```

**Build instructions:**
```
git clone https://github.com/Henner4746/code-autofill.git
cd code-autofill/android
git checkout v2.0.0
rustup default 1.95.0
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
cargo install cargo-ndk --version 4.1.2 --locked
./gradlew assembleRelease
# JDK 17+ (tested target: JDK 21), Android SDK 36, NDK 28.2.13676358, Rust 1.95.0 and cargo-ndk 4.1.2 (rust/crates/codehop-android/README.md).
# Output: app/build/outputs/apk/release/ (unsigned unless ~/.code-autofill/signing/keystore.properties exists)
```

**AI Assistance Level / AI Tool(s) / What did the tools help with:**
Diese Felder füllt der Maintainer **selbst und wahrheitsgemäß** aus.
Die Auswahl reicht von "None" bis "Dominant – Most code or content was AI-generated".
Nenne die Werkzeuge konkret (z. B. Claude Code, Codex) und beschreibe ehrlich, wofür sie genutzt wurden.
Die beiden Checkboxen "reviewed and edited all AI-generated outputs" und "ran manual tests and manually verified all changes" nur ankreuzen, wenn das stimmt.

**Further Notices:**
```
I am the developer. targetSdk is intentionally 36 (Android 17 holds OTP SMS for apps targeting 37).
The app works on its own (SMS, and mail after sign-in); the self-hosted companion from the same repository is optional. There is no developer-run service.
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
- gradlew-fdroid (ordnet AGP 9.4 Gradle 9.6.0 zu): <https://gitlab.com/fdroid/gradlew-fdroid/-/blob/main/gradlew.py>
- Gradle-Prüfsummen (enthält 9.6.0): <https://gitlab.com/fdroid/gradle-transparency-log/-/blob/master/checksums.json>
- F-Droid-Diskussion zu KI: <https://gitlab.com/fdroid/admin/-/issues/641>, <https://gitlab.com/fdroid/admin/-/issues/699>
- IzzyOnDroid App Inclusion Policy (Release-Schlüssel, 30 MB, Fastlane, KI-Regel): <https://izzyondroid.org/docs/general/AppInclusionPolicy/>
- IzzyOnDroid Repo-Info (APKs aus Releases, Scanner, rbtlog): <https://apt.izzysoft.de/fdroid/index/info>
- IzzyOnDroid Anfragen (Codeberg, Vorlage mit KI-Feldern): <https://codeberg.org/IzzyOnDroid/repodata/issues>
- IzzyOnDroid Hinweise zur Prüfung neuer Apps: <https://izzyondroid.org/contributing/NewAppInclusions/>
