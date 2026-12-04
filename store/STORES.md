# Codehop – Wo kann die App veröffentlicht werden?

> Seit 2026-12-04 heißt die App **Codehop** (früher Code Autofill). Paket-ID und Signatur bleiben gleich.
> Store-Titel: `Codehop: 2FA Code Autofill`. Ab Version 1.2.0 liest die App nach Anmeldung Gmail und
> Outlook.com selbst; das betrifft die Einschätzung zu Anti-Features weiter unten.

Stand: **3. Dezember 2026**. Recherche für `click.henrik.codeautofill` (versionName 1.0.0,
versionCode 1, minSdk 30, targetSdk 36, MIT, keine Google-Dienste, keine Tracker).

> [!IMPORTANT]
> Diese Datei ist eine Entscheidungshilfe, keine Rechtsberatung. Bisher wurde nichts
> eingereicht, kein Konto angelegt und nichts bezahlt. Alles, was unten unter
> „Was du selbst tun musst“ steht, erledigt der Maintainer selbst: Konten anlegen, Ausweis
> hochladen, Gebühren zahlen, Formulare absenden.
> Wo Quellen alt, widersprüchlich oder nur aus Foren sind, steht **(unsicher)** dabei.

---

## 1. Kurzfazit

1. **Sofort machen (kostenlos, hohe Chance):** GitHub-Releases (signierte APK) und ein
   **Obtainium-Link** im README, danach **F-Droid** (Details in der F-Droid-Anleitung).
2. **Bald einplanen:** Bei Googles **Android Developer Verification** das Paket
   `click.henrik.codeautofill` und deinen Signaturschlüssel registrieren. In Deutschland ist
   das 2026 noch nicht Pflicht, kommt aber laut Google **2027 weltweit**. Ohne
   Registrierung brauchen Nutzer dann den „Advanced Flow“ (Entwicklermodus plus 24 Stunden
   Wartezeit) oder `adb`.
3. **Google Play nur, wenn du 25 US-$, 12 Tester über 14 Tage und ein echtes Ablehnungsrisiko
   in Kauf nimmst.** Mit `RECEIVE_SMS` ist die Freigabe **unsicher**. Am meisten Aussicht hat
   die Ausnahme „Synchronisierung von SMS zwischen Geräten“ (Cross-Device-Sync). Ein
   realistischer Weg ist eine **Play-Variante ohne SMS-Berechtigung**, die nur
   Gmail-/Outlook-Codes vom PC holt.
4. **IzzyOnDroid: wahrscheinlich Ablehnung.** IzzyOnDroid lehnt laut eigener Richtlinie
   Apps ab, deren Code ganz oder teilweise mit generativer KI erstellt wurde. Der
   1.0.0-Commit trägt öffentlich `Co-Authored-By: Claude …`.
5. **Weglassen:** Amazon (Android-Appstore 2025 eingestellt), Samsung Galaxy Store
   (Android-Apps nur als Firmenverkäufer mit D-U-N-S, unsicher), Huawei AppGallery, APKPure,
   Aptoide. Uptodown und Accrescent höchstens später.

---

## 2. Entscheidungstabelle

| Kanal | Kosten | Was du selbst tun musst | Chance auf Freigabe für eine SMS-App | Aufwand | Empfehlung |
|---|---|---|---|---|---|
| **GitHub Releases** | 0 € | Tag und Release mit signierter APK (für `v1.0.0` erledigt) | Keine Prüfung | ca. 0,5 h je Release | **GO** |
| **Obtainium** | 0 € | Nichts einreichen, nur Badge und Link ins README | Keine Prüfung | ca. 0,5 h | **GO** |
| **F-Droid** (Hauptrepo) | 0 € | GitLab-Konto, Merge Request in `fdroiddata`, Rückfragen beantworten | **Hoch.** SMS ist kein Ausschlussgrund, FOSS und keine Tracker passen | 2–6 h, dann Wochen bis Monate Wartezeit; Merge Request wegen der 3-Monats-Regel realistisch erst ab ca. März 2027 | **GO** (vorbereiten jetzt, einreichen ab ca. März 2027) |
| **Android Developer Verification** (kein Store, aber für alle Kanäle wichtig) | 25 US-$ (Full Distribution) oder kostenlos (Limited, max. 50 Geräte) | Konto in der Android Developer Console, Ausweis, Paket und Schlüssel registrieren | Keine inhaltliche Prüfung, nur Identität | 1–2 h plus einige Tage Prüfung | **SPÄTER**, aber vor der globalen Pflicht 2027 |
| **Google Play** | 25 US-$ einmalig | Konto, Ausweis, Android-Gerät bestätigen, 12 Tester 14 Tage lang, Formulare (SMS, Vordergrunddienst, Datensicherheit, DSA-Händlerstatus), Demo-Videos | **Unsicher, eher niedrig bis mittel** mit `RECEIVE_SMS`. **Mittel bis hoch** ohne SMS | 15–30 h plus mindestens 3–4 Wochen Kalenderzeit | **SPÄTER**, am besten als Variante ohne SMS |
| **IzzyOnDroid** | 0 € | Issue auf Codeberg | **Niedrig** wegen der Regel gegen KI-generierten Code. Technisch würde die App sonst passen | 1–2 h | **SKIP**, solange die Regel gilt |
| **Accrescent** | 0 € | Freischaltung per Mail an contact@accrescent.app erbitten, Split-APKs aus dem AAB | Unklar. Registrierung nur per Allowlist | 3–6 h | **SPÄTER** |
| **Uptodown** | 0 € | Konto in der Uptodown Developers Console, APK hochladen | Wahrscheinlich ja, aber unbelegt | 1–2 h | **SPÄTER** (optional, wenig Nutzen) |
| **Samsung Galaxy Store** | keine Gebühr | Samsung-Konto, „Commercial Seller“-Status. Für Android-Apps wohl Firma mit D-U-N-S nötig **(unsicher)** | Unklar. Kein veröffentlichtes SMS-Regelwerk gefunden. Prüfer können die App ohne PC-Companion kaum testen | hoch | **SKIP** |
| **Huawei AppGallery** | wohl kostenlos **(unsicher)** | Huawei-ID, Ausweis-Verifizierung, Prüfung | Unklar. „Apps mit unvollständigen Funktionen können abgelehnt werden“ | mittel bis hoch | **SKIP** |
| **Amazon Appstore** | – | – | Nicht möglich: Android-Appstore seit 20.08.2025 eingestellt. Fire-Geräte haben kein SMS | – | **SKIP** |
| **Aptoide (Aptoide Connect)** | evtl. 69 US-$/Jahr für manuelle Einreichung **(unsicher)** | Konto, Formular | Unklar | mittel | **SKIP** |
| **APKPure** | ? | Kein offizielles Entwicklerportal gefunden | Unklar | ? | **SKIP** |

---

## 3. Querschnittsthema: Android Developer Verification

Dieses Programm betrifft **alle** Kanäle, auch GitHub und F-Droid.

**Stand laut Google [1][2][3]:**

- **August 2026:** Entwickler-APIs, Limited-Distribution-Konten und der „Advanced Flow“
  für Power-User sind gestartet.
- **30. September 2026:** Durchsetzung nur in **Brasilien, Indonesien, Singapur und Thailand**,
  nur für Installationen aus „teilnehmenden Stores“: Google Play, HONOR App Market, OPPO App
  Market, **Samsung Galaxy Store**, Transsion Palm Store, vivo V-Appstore, Xiaomi GetApps [2].
- **2027 und später:** Ausweitung auf **alle Apps auf zertifizierten Geräten weltweit**
  (Android 8 und neuer). Ein genaues Datum für Deutschland nennt Google nicht.
- Für Sideloading und Stores außerhalb der Liste (F-Droid, GitHub) gilt laut FAQ vom
  15.07.2026 im Moment **noch nichts** [3].

**Was das für Codehop heißt:**

| Weg | Folge für Nutzer ab der globalen Pflicht 2027 |
|---|---|
| Paket und Schlüssel bei Google registriert (Full Distribution) | Installation wie heute |
| Limited Distribution (kostenlos, ohne Ausweis) | Nur bis 50 Geräte, Nutzer brauchen eine Einladung. Ungeeignet für eine öffentliche App |
| Nicht registriert | Nutzer müssen einmal den **Advanced Flow** einrichten: Entwicklermodus, Hinweis „wirst du gedrängt?“, Neustart, **24 Stunden warten**, biometrisch bestätigen. Danach „Trotzdem installieren“. Updates nicht registrierter Apps scheitern, sobald der Advanced Flow wieder aus ist [3] |
| `adb install` | Geht immer ohne Registrierung [3] |

**Checkliste (nur du):**

- [ ] Entscheiden: Play-Konto (dann läuft die Registrierung über die Play Console, keine zweite
      Gebühr [3]; laut Google registriert Play 99 % der Play-Apps automatisch [1]) **oder** eigenes Konto in der Android Developer Console (25 US-$,
      amtlicher Ausweis, E-Mail und Telefon per Einmalcode) [3][4].
- [ ] Paketnamen `click.henrik.codeautofill` registrieren und den **SHA-256-Fingerabdruck
      deines Release-Schlüssels** hinterlegen [5].
- [ ] Wenn F-Droid mit **eigenem F-Droid-Schlüssel** signiert, auch dessen Fingerabdruck aus der
      F-Droid-APK eintragen [5]. Mit **reproduzierbaren Builds** liefert F-Droid deine eigene
      Signatur aus, dann reicht ein Schlüssel.
- [ ] **Den Release-Schlüssel sicher aufbewahren** (Backup offline). Laut Google gilt: „Wenn du
      deinen Signaturschlüssel verlierst, kannst du deine Pakete nicht registrieren“ [3].

**Hinweis:** F-Droid lehnt das Programm öffentlich ab (offener Brief vom 24.02.2026 [6]).
Berichte über einen „F-Droid 2.0“-Client sind Sekundärquellen **(unsicher)** [7].

---

## 4. Checklisten je Kanal

### 4.1 GitHub Releases – GO

- [x] Tag `v1.0.0` und GitHub-Release mit **signierter** APK
      `code-autofill-1.0.0.apk` (veröffentlicht am 03.12.2026). Companion-Dateien im selben Release sind kein Problem, solange
      nur **eine** `.apk` dabei ist. Das hilft Obtainium und IzzyOnDroid.
- [ ] SHA-256 der APK und den Zertifikats-Fingerabdruck in die Release-Notes schreiben.
- [ ] Im README erklären: Ab Android 13 bzw. 15 kann eine **per Browser installierte** App die
      SMS-Berechtigung erst nach **„Eingeschränkte Einstellungen zulassen“** bekommen
      (App-Info, Drei-Punkte-Menü). Welche Installationswege genau betroffen sind, ist je nach
      Android-Version und Hersteller verschieden **(unsicher)** [8].
- Aufwand: ca. 0,5 h je Release. Kosten: 0 €.

### 4.2 Obtainium – GO (keine Einreichung)

Obtainium lädt Updates direkt aus GitHub-Releases. Anmelden musst du nichts.

- [ ] Badge-Grafik `assets/graphics/badge_obtainium.png` aus dem Obtainium-Repo **ins eigene Repo
      kopieren**. Das Wiki rät davon ab, sie direkt von `raw.githubusercontent.com` einzubinden.
      Anzeigegröße etwa 161×48 [9].
- [ ] Link im README:
      `https://apps.obtainium.imranr.dev/redirect?r=obtainium://add/https://github.com/Henner4746/code-autofill`
      Ein nacktes `obtainium://…` tut nichts, wenn Obtainium nicht installiert ist. Die
      Redirect-Seite bietet dann den Download an [9]. Das Wiki zeigt den Redirect am Beispiel
      `obtainium://app/…`. Ob er auch mit `add/` funktioniert, einmal am Handy testen.
- Aufwand: 0,5 h. Kosten: 0 €.

### 4.3 F-Droid – GO (Kurzfassung, Details in der F-Droid-Anleitung)

- Bedingungen: FLOSS-Lizenz (MIT passt), Build aus dem Quellcode mit reiner FOSS-Toolchain,
  keine proprietären Tracker oder Analysedienste, keine nachgeladenen Binärdateien ohne
  Zustimmung [10]. Codehop nutzt `androidx.autofill`, `androidx.browser` und AppAuth (Apache-2.0), das passt.
- SMS-Zugriff und Klartext-HTTP sind **kein** Ausschlussgrund. Anti-Features sind nur
  Warnhinweise [10]. Für den Companion allein wäre eher kein
  Anti-Feature zu erwarten. Seit 1.2.0 liest die App nach optionaler Anmeldung Gmail und
  Microsoft Graph; dafür ist `NonFreeNet` wahrscheinlich und im Entwurf der YAML-Datei schon
  eingetragen (Ermessen der Prüfer).
- **KI-Code:** Bei F-Droid gibt es keine Verbotsregel. Ein Entwurf (Issue #699) sagt, F-Droid
  „befürwortet und verbietet“ generative KI nicht, und Offenlegung wird empfohlen, nicht
  verlangt. Ob der Entwurf beschlossen ist, ist **unklar** [11].
- Was du selbst tun musst: GitLab-Konto anlegen, Merge Request in `fdroid/fdroiddata` stellen,
  Rückfragen beantworten.
- **Build-Werkzeuge:** AGP 9.4.1 und Gradle 9.6.0 sind neu, laut `gradlew-fdroid` und dem
  Gradle-Prüfsummen-Log von F-Droid aber unterstützt (Details in `fdroid/SUBMIT.md`). Ein echter
  Build auf dem F-Droid-Server steht noch aus.
- **3-Monats-Regel:** Laut Inclusion Policy (Qualität, Punkt 6) soll eine App mindestens
  3 Monate öffentlich entwickelt worden sein. Das Repo ist seit 03.12.2026 öffentlich, also
  Merge Request realistisch ab etwa März 2027.
- Aufwand: 2–6 h, dann oft Wochen bis Monate bis zur Aufnahme. Kosten: 0 €.

### 4.4 Google Play – SPÄTER (am besten als Variante ohne SMS)

**Konto und Kosten** [4][12]

- [ ] Persönliches Entwicklerkonto: **25 US-$ einmalig**. Ausweis und persönliche Daten, die
      Prüfung dauert etwa 3 Werktage. Vorher kannst du nichts veröffentlichen.
- [ ] Zugang zu einem Android-Gerät über die Play-Console-App bestätigen (gilt für
      persönliche Konten).
- [ ] **Geschlossener Test:** Konten, die nach dem 13.11.2023 angelegt wurden, brauchen
      **mindestens 12 Tester, die 14 Tage ohne Unterbrechung** angemeldet sind. Danach
      beantragst du den Produktionszugang, und beim Antrag müssen noch 12 Tester angemeldet
      sein [12]. Laut Erfahrungsberichten kann der Zähler stehen bleiben, wenn Tester
      abspringen **(unsicher)**. Achtung: Ohne eigenen PC-Companion können Tester die App kaum
      sinnvoll nutzen. Du brauchst also 12 Leute, die den Companion wirklich installieren.
- [ ] **DSA-Händlerstatus (EU):** Die Erklärung muss bis **1. Februar 2027** abgegeben sein.
      Als „Händler“ werden Kontaktdaten öffentlich angezeigt. Ob eine kostenlose Hobby-App
      „Nicht-Händler“ ist, entscheidest du selbst (keine Rechtsberatung) [13].
- [ ] Datenschutzerklärung (URL) und Abschnitt **Datensicherheit** ausfüllen. SMS-Inhalte
      verlassen das Gerät (zum eigenen PC). Wie Google das bei selbst gehosteten Zielen
      einordnet, prüfen **(unsicher)**.
- [ ] Hochladen als **AAB**. **Play App Signing** mit „vorhandenem Schlüssel“ wählen, damit
      Play-, GitHub- und F-Droid-Builds dieselbe Signatur haben und Updates über die Kanäle
      hinweg funktionieren. Sonst gibt es Signaturkonflikte.

**Target API** [14]

- Seit **31.08.2026** müssen neue Apps und Updates **API 36** als Ziel haben. Codehop
  (targetSdk 36) erfüllt das. Bis zum **1.11.2026** gab es eine Verlängerung auf Antrag, die
  ist vorbei.
- **Konflikt in Sicht:** Erfahrungsgemäß kommt jedes Jahr im August die nächste Stufe,
  vermutlich **API 37 im August 2027**. Ein offizielles Datum gibt es noch nicht. Bei
  targetSdk 37 hält Android 17 OTP-SMS zurück (deshalb bewusst 36, siehe auch [15]). Auf Play
  wäre das ab etwa Herbst 2027 ein Problem. F-Droid und GitHub sind davon nicht betroffen.

**SMS-Berechtigung (`RECEIVE_SMS`) – der Knackpunkt** [16][17]

- Wer nicht Standard-SMS-App ist, bekommt SMS-Rechte **nur über eine Ausnahme**, beantragt per
  **Permissions Declaration Form** in der Play Console. Google prüft jeden Fall einzeln.
- Passende Ausnahmen laut Richtlinie:
  - **„Cross-device synchronization or transfer of SMS or calls“** (Synchronisierung von SMS
    und Anrufen zwischen Geräten, z. B. Handy und Laptop). `RECEIVE_SMS` ist hier
    ausdrücklich erlaubt.
  - **„Connected device companion apps“** (Begleit-Apps für verbundene Geräte).
- **Ausdrücklich nicht erlaubt:**
  - „Account or device authentication via broad access to SMS“, also Anmeldung oder
    Verifizierung über breiten SMS-Zugriff. Google verweist auf SMS Retriever, SMS User
    Consent und die Digital Credentials API. Die passen aber nur für die **eigenen** Codes
    einer App, nicht für die Codes fremder Dienste.
  - „SMS or phone notification enhancement“, also SMS-Benachrichtigungen aufwerten, wenn
    man nicht Standard-Handler ist.
- **Ehrliche Einschätzung:** Die App wird mit „2FA-Codes automatisch einfügen“ beworben. Ein
  Prüfer kann das schnell als OTP- bzw. Authentifizierungs-Nutzung oder als
  „Benachrichtigungs-Aufwertung“ einordnen, und das ist abgelehnt. Gute Aussicht besteht nur,
  wenn die **Hauptfunktion wirklich und erkennbar** die Weiterleitung eingehender SMS an den
  eigenen PC ist. Dieselbe Darstellung gehört in Beschreibung, Erklärung und Demo-Video, und
  sie muss **wahr** sein. Bitte nichts beschönigen: Falsche Angaben können das Konto kosten.
- Präzedenzfall: KDE Connect (PC-Begleit-App mit SMS) flog 2019 aus Play und wurde nach den
  Formularen wieder freigeschaltet [18]. Das war ein großes, bekanntes Projekt. Für einen
  Einzelentwickler ist das keine Garantie.
- **Prüferproblem:** Ohne laufenden Companion auf einem PC kann der Prüfer nichts testen. Du
  brauchst eine sehr genaue Anleitung und ein Video mit dem kompletten Ablauf (SMS kommt an,
  erscheint auf dem PC). Fehlt das, droht die Ablehnung als „nicht nachvollziehbar“.

**Vordergrunddienst `specialUse`** [19][20]

- Wird geprüft. In der Play Console pro Typ angeben: Beschreibung der Funktion, Folgen bei
  Unterbrechung, **Link zu einem Demo-Video**, Anwendungsfall aus der Liste oder Freitext.
- `specialUse` ist laut Google nur „in begrenzten Fällen“ zulässig. Begründung: dauerhafte
  Long-Poll-Verbindung zum eigenen PC ohne Google-Push-Dienste. Das ist plausibel, aber nicht
  sicher.

**`REQUEST_IGNORE_BATTERY_OPTIMIZATIONS`**

- Google Play erlaubt das nur für bestimmte Kernfunktionen **(unsicher, aktuelle Liste nicht
  gefunden)**. Für eine Play-Variante besser die Berechtigung weglassen und den Nutzer nur zu
  den Akku-Einstellungen schicken (`ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS`, braucht keine
  Berechtigung).

**Empfohlene Play-Strategie (falls überhaupt):**

1. Eine Variante **„play“ ohne `RECEIVE_SMS`** (und ohne Akku-Ausnahme-Berechtigung): nur
   Gmail-/Outlook-Codes vom PC, Zwischenablage und Autofill. Dann entfällt die SMS-Erklärung,
   und es bleibt nur die Prüfung des Vordergrunddienstes.
2. Die Vollversion mit SMS über F-Droid und GitHub.
3. Erst danach, wenn gewünscht, die SMS-Ausnahme „Cross-Device-Sync“ beantragen.

Code-Änderungen dafür (Build-Flavor) sind **nicht** Teil dieser Recherche.

- Aufwand: 15–30 h (Formulare, Videos, Grafiken, Tester organisieren) plus mindestens
  3–4 Wochen Kalenderzeit. Kosten: 25 US-$.

### 4.5 IzzyOnDroid – SKIP (solange die KI-Regel gilt)

- Technisch würde die App passen: FOSS, APK aus GitHub-Releases unter etwa 30 MB, mit
  Release-Schlüssel signiert, Fastlane-Metadaten mit Icon und Screenshots vorhanden. Klartext-Verkehr soll vermieden
  werden, sonst wird eine Network Security Config empfohlen, und die ist vorhanden [21].
- **Aber:** In der Inclusion Policy steht, dass Apps abgelehnt werden, die „ganz oder teilweise
  mit generativen KI-Tools erstellt“ wurden („Vibe-coded apps will be rejected“). Nur
  Dokumentation darf LLM-Text enthalten. Mangelnde Transparenz kann zur Ablehnung führen [21].
- Der 1.0.0-Commit trägt `Co-Authored-By: Claude …`. Wenn du trotzdem einreichst, dann nur
  offen und ehrlich. Erwarte eine Ablehnung.
- Einreichung (falls doch): Issue unter https://codeberg.org/IzzyOnDroid/repodata/issues [22].

### 4.6 Accrescent – SPÄTER

- Registrierung **nur für freigeschaltete Nutzer**. Anfrage per Mail an contact@accrescent.app.
  Login nur über GitHub [23].
- Keine Einzel-APK: Accrescent nimmt nur **Split-APKs** (aus dem AAB mit bundletool ≥ 1.11.4)
  an. Die App muss vom Entwickler selbst signiert sein [23][24].
- Accrescent nimmt weiter Apps ohne Googles Developer Verification an (Blog, 25.11.2025) [24].
- Zielgruppe sind vor allem GrapheneOS-Nutzer, eine kleine, aber passende Gruppe. Ob SMS-Apps
  akzeptiert werden, ist **unklar**.

### 4.7 Uptodown – SPÄTER (optional)

- Kostenlos über die Uptodown Developers Console, laut Uptodown selbst [25]. Den
  Einreichungsablauf und die Prüfregeln für Berechtigungen wurden **nicht** gefunden.
- Nutzen: eher gering, die Reichweite liegt vor allem in Spanien und Lateinamerika. Bei
  datenschutzbewussten Nutzern hat Uptodown keinen besonderen Ruf.

### 4.8 Samsung Galaxy Store – SKIP

- Keine Anmelde- oder Jahresgebühr [26].
- Laut Samsung-Forum brauchen Android-Apps (außer Themes) den Status **„Corporate Commercial
  Seller“ mit D-U-N-S-Nummer**. Einen Verzicht gebe es nicht. Die Beiträge stammen aus
  2022–2024, für 2026 nicht bestätigt **(unsicher)** [27].
- Die Richtlinien verlangen eine Datenschutzerklärung, nicht mehr Berechtigungen als nötig und
  Testzugänge für Prüfer. „Trial- oder Beta-Versionen“ sind verboten. Eigene SMS-Regeln wurden
  nicht gefunden [28].
- Der Galaxy Store ist ein „teilnehmender Store“ bei der Developer Verification, du müsstest
  dich also ohnehin bei Google registrieren [2].

### 4.9 Huawei AppGallery – SKIP

- Einzelentwickler mit Ausweis-Verifizierung sind möglich. Laut Sekundärquelle ist das
  kostenlos **(unsicher)** [29].
- Die Prüfrichtlinie nennt keine SMS-Sonderregeln. Sie sagt aber, Apps „mit unvollständigen
  Funktionen“ können abgelehnt werden [30]. Ohne Companion wirkt die App unvollständig.
- Aktuelle Huawei-Geräte mit HarmonyOS NEXT führen keine Android-APKs mehr aus **(nicht
  überprüft)**. Die Reichweite in Deutschland ist klein.

### 4.10 Amazon Appstore – SKIP

- Amazon hat den Appstore für Android-Geräte am **20.08.2025** eingestellt. Neue Android-Apps
  konnte man schon ab Februar 2025 nicht mehr einreichen. Geblieben sind nur Fire-Tablets und
  Fire TV [31]. Die haben kein SMS, die App wäre dort nutzlos.

### 4.11 Aptoide – SKIP

- Läuft über **Aptoide Connect** (früher Catappult). Für Apps, die nicht bei Google Play sind,
  gibt es eine manuelle Einreichung per Formular. Laut einer Drittquelle kostet sie
  **69 US-$/Jahr (unsicher)** [32].
- Aptoide hat bei datenschutzbewussten Nutzern einen gemischten Ruf. Der Nutzen ist gering.

### 4.12 APKPure – SKIP

- Ein offizielles, dokumentiertes Entwicklerportal wurde nicht gefunden. APKPure spiegelt vor
  allem Play-Apps. Eine Einreichung lohnt sich nicht. Falls dort irgendwann ein inoffizieller
  Spiegel auftaucht: Die Signatur ist im Release dokumentiert (siehe 4.1).

### Nebenbei: „Registered App Stores“

Google hat für alternative **Store-Betreiber** ein Programm gestartet, das 10.000 US-$ pro
Jahr kostet und eine MASA-Zertifizierung verlangt [33]. Für dich als App-Entwickler ist es
**nicht** relevant. Es kann aber erklären, warum manche Stores künftig bequemer installieren
(Ein-Tipp-Installation, Hintergrund-Updates).

---

## 5. Was vor jeder Einreichung im Repo fehlt (keine Store-Aktion)

- [x] Icon (512×512), Feature-Grafik (1024×500) und je 4 Screenshots (1080×1920) für `de-DE` und
      `en-US` liegen in `fastlane/metadata/android/*/images/` und sind committet.
      Die App ist seit 1.0.0 auf Englisch und Deutsch verfügbar, die englischen Screenshots passen
      also zur Oberfläche. Das Launcher-Icon basiert wie das Store-Icon auf `assets/logo.svg`.
      Offen: Die Screenshots sind gerenderte Mockups, keine echten Bildschirmfotos.
- [ ] Datenschutzerklärung als feste URL, z. B. eine Datei im Repo oder GitHub Pages.
      Brauchen Play, Samsung und Huawei.
- [ ] Ein kurzes Demo-Video des kompletten Ablaufs (SMS kommt an, Code erscheint auf PC und in
      der Tastatur). Brauchen die Play-Formulare für SMS und Vordergrunddienst.
- [ ] Release-Schlüssel sicher sichern, SHA-256-Fingerabdruck notieren.

---

## 6. Offene Punkte und Unsicherheiten

- Wann genau die Developer Verification **in Deutschland** greift, sagt Google nicht
  („2027 and beyond“).
- Ob Google die SMS-Ausnahme „Cross-Device-Sync“ einem Einzelentwickler mit OTP-Fokus gewährt:
  Es wurde kein aktueller Bericht über eine Freigabe gefunden, nur der KDE-Connect-Fall
  von 2019.
- Termin für die Play-Pflicht API 37: nicht offiziell, erwartet August 2027.
- Samsung: D-U-N-S-Pflicht nur aus älteren Forenbeiträgen belegt.
- Aptoide-Preise, Uptodown-Ablauf, APKPure-Portal: nicht aus offiziellen Quellen bestätigt.
- F-Droid-KI-Richtlinie: nur Entwurf. IzzyOnDroid: Verbotsregel ohne Datumsangabe auf der Seite.

---

## 7. Quellen

1. Android developer verification (Übersicht, Zeitplan): https://developer.android.com/developer-verification
2. Developer verification Guides (teilnehmende Stores, Länder, Limited Distribution): https://developer.android.com/developer-verification/guides
3. Developer verification FAQ (Gebühr, adb, Advanced Flow, 24 h, Stand bis 30.11.2026): https://developer.android.com/developer-verification/guides/faq
4. Play Console Hilfe – Konto erstellen, Identitätsprüfung, 25 US-$: https://support.google.com/googleplay/android-developer/answer/9198012?hl=en
5. Registrierung von Open-Source-Apps (Schlüssel von Repos wie F-Droid): https://developer.android.com/developer-verification/guides/open-source-app-registration
6. F-Droid: Open Letter Opposing Android Developer Verification (24.02.2026): https://f-droid.org/2026/02/24/open-letter-opposing-developer-verification.html
7. Sekundärquelle zu F-Droid 2.0: https://pinggy.io/blog/f_droid_2_0_android_developer_verification/
8. Android 15 Restricted Settings (Android Authority): https://androidauthority.com/android-15-restricted-settings-sideloading-3481098
9. Obtainium Wiki – Deep Links & Badge: https://wiki.obtainium.imranr.dev/deep_links und https://github.com/ImranR98/Obtainium
10. F-Droid Inclusion Policy: https://f-droid.org/docs/Inclusion_Policy/
11. F-Droid Interim Policy on Use of Generative AI (Entwurf): https://gitlab.com/fdroid/admin/-/issues/699
12. Play Console – Testanforderungen für neue persönliche Konten: https://support.google.com/googleplay/android-developer/answer/14151465?hl=en
13. Play Console – Händlerstatus (DSA), Frist 01.02.2027: https://support.google.com/googleplay/android-developer/answer/17594752?hl=en
14. Target-API-Anforderungen Google Play: https://support.google.com/googleplay/android-developer/answer/11926878?hl=en und https://developer.android.com/google/play/requirements/target-sdk
15. KDE-Bug zu Android 17 / READ_RESTRICTED_MESSAGES (Kontext OTP-Zurückhaltung): https://bugs.kde.org/show_bug.cgi?id=523424
16. Play-Richtlinie SMS- und Anrufliste-Berechtigungen (Ausnahmen, ungültige Nutzungen): https://support.google.com/googleplay/android-developer/answer/9047303?hl=en
17. Play Console – Use of SMS or Call Log permission groups: https://support.google.com/googleplay/android-developer/answer/10208820?hl=en
18. KDE Connect wieder bei Google Play mit SMS (2019): https://www.omgubuntu.co.uk/2019/03/hurrah-kde-connect-is-back-on-the-google-play-store
19. Play Console – Vordergrunddienst-Typen deklarieren: https://support.google.com/googleplay/android-developer/answer/13392821?hl=en
20. Play-Richtlinien-Vorschau 2026 (u. a. specialUse, Geofencing): https://support.google.com/googleplay/android-developer/answer/16965181?hl=en
21. IzzyOnDroid App Inclusion Policy (inkl. KI-Regel): https://izzyondroid.org/docs/general/AppInclusionPolicy/
22. IzzyOnDroid – Neue Apps aufnehmen: https://izzyondroid.org/contributing/NewAppInclusions/
23. Accrescent Doku (Allowlist, Split-APKs): https://accrescent.app/docs/print.html
24. Accrescent Blog zur Developer Verification (25.11.2025): https://accrescent.app/blog/posts/android-developer-verification/
25. Uptodown-CEO-Interview (kostenlos für Entwickler): https://www.pocketgamer.biz/interview/81711/uptodown-ceo-luis-hernndez-on-the-rise-of-alternative-app-stores/
26. Samsung Galaxy Store – Vorbereitung/FAQ: https://developer.samsung.com/galaxy-store/prepare.html
27. Samsung-Forum „Change to Seller Registration Requirements“: https://forum.developer.samsung.com/t/change-to-seller-registration-requirements/22583?page=4
28. Samsung App Distribution Guide: https://developer.samsung.com/galaxy/distribute/distribution-guide
29. Huawei Developer Registrierung/Verifizierung: https://developer.huawei.com/consumer/en/doc/start/10104
30. Huawei AppGallery Prüfrichtlinien: https://developer.huawei.com/consumer/en/doc/app/50104-03
31. Amazon Developer Blog – Ende des Appstores für Android: https://developer.amazon.com/apps-and-games/blogs/2025/02/upcoming-changes-to-amazon-appstore-for-android-devices-and-coins-program
32. Aptoide Connect – App Submission: https://docs.catappult.io/docs/app-submission-overview
33. Registered App Stores (für Store-Betreiber): https://developer.android.com/registered-app-stores/enroll
