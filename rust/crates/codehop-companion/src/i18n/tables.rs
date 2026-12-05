// The strings of companion/src/i18n.js. Differences are listed in i18n/mod.rs.

pub(crate) static EN: &[(&str, &str)] = &[
    ("common.yes", "yes"),
    ("common.no", "no"),
    ("common.missing", "MISSING"),
    ("common.skipped", "Skipped."),
    ("prompt.yesNoDefaultYes", "[Y/n]"),
    ("prompt.yesNoDefaultNo", "[y/N]"),
    ("state.starting", "starting"),
    ("state.connecting", "connecting"),
    ("state.disconnected", "disconnected"),
    ("state.missing", "missing"),
    ("state.idle", "ready (IDLE)"),
    ("state.ready", "ready"),
    ("state.fast", "fast (code field open)"),
    ("state.error", "error"),
    ("index.gmailNotSetUp", "[gmail] not set up"),
    ("index.outlookNotSetUp", "[outlook] not set up"),
    (
        "index.nudge",
        "[nudge] Code field on {host} - polling the mailboxes fast now",
    ),
    ("index.config", "Configuration: {path}"),
    ("index.ingestError", "[ingest] Error:"),
    (
        "ingest.code",
        "[code] {source} {sender} -> {code} (domains: {domains}, auto: {auto})",
    ),
    (
        "services.localUnreadable",
        "[services] services.local.json could not be read:",
    ),
    (
        "services.localEntriesSkipped",
        "[services] services.local.json: {count} entries without id, name or with a malformed list were ignored",
    ),
    ("server.error", "[server] Error:"),
    ("server.tooLarge", "request body too large"),
    (
        "server.listening",
        "[server] running on http://{host}:{port}",
    ),
    ("server.wsConnected", "[ws] {client} connected"),
    ("server.wsDisconnected", "[ws] {client} disconnected"),
    ("server.wsError", "[ws] {client} error: {message}"),
    (
        "server.portInUse",
        "[server] port {port} is already in use; is the companion already running? (codehop-companion doctor)",
    ),
    ("gmail.error", "[{name}] Error: {message}"),
    (
        "gmail.retry",
        "[{name}] Could not load a new mail ({message}); trying again shortly",
    ),
    (
        "gmail.skipped",
        "[{name}] Gave up on a mail that could not be loaded: {message}",
    ),
    (
        "gmail.folderMissing",
        "Folder {folder} is not visible over IMAP (Gmail > Settings > Labels > \"Show in IMAP\")",
    ),
    ("gmail.connected", "[{name}] connected: {path}"),
    (
        "gmail.authFailed",
        "Sign-in failed - check the app password (it stops working when the Google password changes)",
    ),
    (
        "outlook.notSignedIn",
        "Not signed in - run \"codehop-companion setup\"",
    ),
    (
        "outlook.throttled",
        "Microsoft is throttling ({status}), waiting {seconds}s",
    ),
    ("outlook.headersError", "[outlook] Headers:"),
    (
        "outlook.loginExpired",
        "Sign-in expired - run \"codehop-companion setup outlook\"",
    ),
    ("setup.title", "{app} - setup"),
    ("setup.config", "Configuration: {path}"),
    ("setup.askGmail", "Set up Gmail?"),
    ("setup.askOutlook", "Set up Outlook/Hotmail?"),
    ("setup.askPhone", "Pair an Android phone?"),
    (
        "setup.done",
        "Done. Start with:  codehop-companion   (or autostart: codehop-companion autostart install)",
    ),
    (
        "setup.autoUpdate",
        "The companion updates itself from the signed GitHub releases (one check a day). To turn this off, add \"autoUpdate\": false to config.json.",
    ),
    ("setup.tokens.title", "=== Chrome extension ==="),
    (
        "setup.tokens.extensionToken",
        "Extension token (enter it in the extension settings):",
    ),
    ("setup.tokens.port", "Port: {port}"),
    ("setup.gmail.title", "=== Gmail ==="),
    (
        "setup.gmail.needAppPassword",
        "You need an app password (2-Step Verification must be on):",
    ),
    (
        "setup.gmail.appPasswordLink",
        "  https://myaccount.google.com/apppasswords  -> name e.g. \"Codehop\" -> copy the 16 characters",
    ),
    ("setup.gmail.address", "Gmail address{current}: "),
    ("setup.gmail.password", "App password (stored encrypted): "),
    (
        "setup.gmail.ok",
        "OK: Gmail connected. All Mail: {all} - Spam: {spam}",
    ),
    (
        "setup.gmail.showInImap",
        "  -> In Gmail: Settings > Labels > tick \"Show in IMAP\" for \"All Mail\" and \"Spam\".",
    ),
    ("setup.gmail.failed", "Error: sign-in failed: {message}"),
    (
        "setup.outlook.title",
        "=== Outlook / Hotmail (Microsoft account) ===",
    ),
    (
        "setup.outlook.intro",
        "Microsoft only allows reading mail through your own (free) app registration. Once, about 5 minutes:",
    ),
    (
        "setup.outlook.step1",
        "  1. Open https://entra.microsoft.com with your Microsoft account",
    ),
    (
        "setup.outlook.step1a",
        "     (If \"Microsoft Services\" is shown as the directory: create a free Azure account,",
    ),
    (
        "setup.outlook.step1b",
        "      then you get your own \"Default Directory\".)",
    ),
    (
        "setup.outlook.step2",
        "  2. App registrations > New registration",
    ),
    (
        "setup.outlook.step2a",
        "     Name: Codehop - Account types: \"Personal Microsoft accounts only\"",
    ),
    (
        "setup.outlook.step2b",
        "     Redirect URI: \"Public client/native\" -> http://localhost",
    ),
    (
        "setup.outlook.step3",
        "  3. Authentication > \"Allow public client flows\" = Yes",
    ),
    (
        "setup.outlook.step4",
        "  4. API permissions > Microsoft Graph > Delegated: Mail.Read, offline_access",
    ),
    (
        "setup.outlook.step5",
        "  5. Copy the \"Application (client) ID\"",
    ),
    ("setup.outlook.clientId", "Application ID{current}: "),
    (
        "setup.outlook.badClientId",
        "That does not look like an application ID (format xxxxxxxx-xxxx-...).",
    ),
    (
        "setup.outlook.signIn",
        "Now sign in in the browser window that opens (if none opens, open this address):",
    ),
    (
        "setup.outlook.ok",
        "OK: Signed in as {user}. The sign-in stays stored encrypted.",
    ),
    ("setup.outlook.failed", "Error: sign-in failed: {message}"),
    (
        "setup.outlook.hintPersonal",
        "  -> Choose \"Personal Microsoft accounts only\" in the registration.",
    ),
    (
        "setup.outlook.hintPublicClient",
        "  -> Set \"Allow public client flows\" to Yes.",
    ),
    (
        "setup.outlook.browserDone",
        "Signed in. You can close this window and return to Codehop.",
    ),
    (
        "setup.outlook.browserFailed",
        "The sign-in did not work. Close this window and try again in Codehop.",
    ),
    ("setup.phone.title", "=== Android phone ==="),
    (
        "setup.phone.whichAddress",
        "Which address can the phone reach? [1]: ",
    ),
    (
        "setup.phone.noAddress",
        "No home network or Tailscale address found on this PC. The app only pairs with private LAN addresses (192.168.x, 10.x, 172.16-31.x) or Tailscale (100.64-127.x). Connect the PC to your home network or Tailscale, then run: codehop-companion setup phone",
    ),
    (
        "setup.phone.badPairing",
        "Error: the app would refuse a pairing link for {url}. Check \"port\" (1-65535) and \"tokens.phone\" (at least 16 characters, no spaces) in the configuration file.",
    ),
    (
        "setup.phone.serverAddress",
        "Server address for the app: {url}",
    ),
    ("setup.phone.token", "Phone token: {token}"),
    (
        "setup.phone.usbFound",
        "Phone found over USB ({device}). Pair the app automatically now?",
    ),
    ("setup.phone.paired", "OK: Pairing data sent to the app."),
    (
        "setup.phone.adbFailed",
        "Error: adb pairing failed: {message}",
    ),
    (
        "setup.phone.manual",
        "In the app, enter the address and token under \"Connection\".",
    ),
    (
        "setup.phone.firewall",
        "For the phone to reach the PC, Windows needs a firewall rule (private network only).",
    ),
    ("setup.phone.adminShell", "PowerShell as administrator:"),
    (
        "setup.phone.legacyRule",
        "  (Remove an old rule \"{rule}\":  Remove-NetFirewallRule -DisplayName \"{rule}\")",
    ),
    (
        "doctor.title",
        "{app} doctor - read-only self-check (changes nothing)",
    ),
    ("doctor.summary", "{ok} OK, {warn} WARN, {fail} FAIL"),
    ("doctor.hint", "Fix: {hint}"),
    ("doctor.crashed", "The self-check stopped with an error:"),
    ("doctor.windowsOnly", "{check}: skipped, Windows only"),
    ("doctor.unreachable", "Cannot reach {host}"),
    (
        "doctor.unreachableHint",
        "Check the internet connection, a proxy or a firewall that blocks outgoing connections",
    ),
    ("doctor.config.ok", "Configuration found: {path}"),
    ("doctor.config.missing", "No configuration at {path}"),
    (
        "doctor.config.missingHint",
        "Run \"codehop-companion setup\" once",
    ),
    (
        "doctor.config.invalid",
        "The configuration cannot be read: {path}",
    ),
    (
        "doctor.config.invalidHint",
        "Fix the JSON, or rename the file and run \"codehop-companion setup\" again",
    ),
    (
        "doctor.config.badPort",
        "Port {port} in the configuration is not a valid port",
    ),
    (
        "doctor.config.badPortHint",
        "Set \"port\" in config.json to a number from 1024 to 65535 (default 47823)",
    ),
    ("doctor.token.extensionOk", "Extension token present"),
    ("doctor.token.extensionMissing", "No extension token"),
    ("doctor.token.phoneOk", "Phone token present"),
    (
        "doctor.token.phoneMissing",
        "No phone token (only needed for the Android app or an SMS forwarder)",
    ),
    (
        "doctor.token.hint",
        "Start the companion once (\"codehop-companion\"): it creates missing tokens",
    ),
    ("doctor.secrets.ok", "Stored secrets decrypt with DPAPI"),
    ("doctor.secrets.none", "No stored secrets (none needed)"),
    (
        "doctor.secrets.missing",
        "Gmail is enabled, but no secrets are stored",
    ),
    (
        "doctor.secrets.fail",
        "Stored secrets cannot be decrypted with DPAPI",
    ),
    (
        "doctor.secrets.failHint",
        "They belong to another Windows user or were copied from another PC: run \"codehop-companion setup\" again",
    ),
    ("doctor.gmail.off", "Gmail not set up"),
    (
        "doctor.gmail.incomplete",
        "Gmail is enabled, but the address or the app password is missing",
    ),
    ("doctor.gmail.hint", "Run \"codehop-companion setup gmail\""),
    (
        "doctor.gmail.ok",
        "Gmail: {host} reachable (sign-in not tested)",
    ),
    ("doctor.outlook.off", "Outlook not set up"),
    (
        "doctor.outlook.noClient",
        "Outlook is enabled, but the application ID is missing or invalid",
    ),
    ("doctor.outlook.notSignedIn", "Outlook: not signed in"),
    (
        "doctor.outlook.hint",
        "Run \"codehop-companion setup outlook\"",
    ),
    (
        "doctor.outlook.ok",
        "Outlook: signed in, {host} reachable (token refresh not tested)",
    ),
    (
        "doctor.port.ok",
        "Companion answers on {host}:{port} ({scope})",
    ),
    ("doctor.port.scopeLocal", "this PC only"),
    ("doctor.port.scopeLan", "this PC and the network"),
    (
        "doctor.port.mismatch",
        "Companion listens on {actual}, but the configuration says {host}",
    ),
    (
        "doctor.port.mismatchHint",
        "Restart the companion so it uses the current configuration",
    ),
    (
        "doctor.port.foreign",
        "Port {port} is used by another program",
    ),
    (
        "doctor.port.foreignHint",
        "Stop that program, or set another \"port\" in config.json and pair the extension and the phone again",
    ),
    (
        "doctor.port.down",
        "Companion is not running on port {port}",
    ),
    (
        "doctor.port.downHint",
        "Start it with \"codehop-companion\", or set up autostart with \"codehop-companion autostart install\"",
    ),
    ("doctor.task.check", "Autostart task"),
    ("doctor.task.ok", "Autostart task \"{name}\" registered"),
    ("doctor.task.missing", "No autostart task \"{name}\""),
    (
        "doctor.task.missingHint",
        "\"codehop-companion autostart install\" starts the companion at every Windows sign-in (optional)",
    ),
    (
        "doctor.task.legacyGone",
        "Old autostart task \"{name}\" is gone",
    ),
    (
        "doctor.task.legacyPresent",
        "Old autostart task \"{name}\" is still registered",
    ),
    (
        "doctor.task.legacyHint",
        "\"codehop-companion autostart install\" replaces it with the task \"{name}\"",
    ),
    ("doctor.firewall.check", "Firewall rule"),
    (
        "doctor.firewall.local",
        "Firewall rule not needed: only this PC can connect (host {host})",
    ),
    ("doctor.firewall.ok", "Firewall rule \"{name}\" present"),
    (
        "doctor.firewall.disabled",
        "Firewall rule \"{name}\" is turned off",
    ),
    (
        "doctor.firewall.disabledHint",
        "Turn it on in Windows Defender Firewall > Inbound rules",
    ),
    (
        "doctor.firewall.legacy",
        "Firewall rule still has the old name \"{legacy}\"",
    ),
    (
        "doctor.firewall.legacyToo",
        "Firewall rule \"{name}\" present, and the old rule \"{legacy}\" too",
    ),
    (
        "doctor.firewall.legacyHint",
        "Run \"codehop-companion autostart install\" in an administrator PowerShell: it leaves only \"{name}\"",
    ),
    (
        "doctor.firewall.missing",
        "No firewall rule \"{name}\": the phone may not reach this PC",
    ),
    (
        "doctor.firewall.addHint",
        "Administrator PowerShell: New-NetFirewallRule -DisplayName \"{name}\" -Direction Inbound -Protocol TCP -LocalPort {port} -Profile Private -Action Allow",
    ),
    (
        "doctor.firewall.unknown",
        "Could not read the firewall rules",
    ),
    ("doctor.version.ok", "Codehop companion {version}"),
    ("doctor.update.check", "Automatic updates"),
    (
        "doctor.update.off",
        "Automatic updates are off (\"autoUpdate\": false in config.json)",
    ),
    (
        "doctor.update.never",
        "Automatic updates on, no check yet (the first runs a few minutes after start)",
    ),
    (
        "doctor.update.current",
        "Automatic updates on, {version} is the newest version (checked {time})",
    ),
    (
        "doctor.update.pending",
        "Update {version} found (checked {time}); it installs as soon as no code is waiting",
    ),
    (
        "doctor.update.failed",
        "Last update check failed ({time}): {reason}",
    ),
    (
        "doctor.update.failedHint",
        "Run \"codehop-companion update\" to try again now; the log (companion.log) has the details",
    ),
    (
        "doctor.update.rolledBack",
        "Update {version} did not start and was rolled back; it is not installed automatically again",
    ),
    (
        "update.noWriteAccess",
        "[update] Automatic updates need write access to {dir}; no updates are installed",
    ),
    (
        "update.stateFailed",
        "[update] Cannot write {path}: {message}",
    ),
    (
        "update.rateLimited",
        "[update] GitHub asked to wait; next check after {time}",
    ),
    ("update.failed", "[update] Update failed: {reason}"),
    ("update.current", "[update] {version} is the newest version"),
    (
        "update.skipRolledBack",
        "[update] {version} was rolled back before and is not installed automatically again",
    ),
    (
        "update.available",
        "[update] Version {version} found, downloading",
    ),
    (
        "update.verified",
        "[update] {version} downloaded; signature, size and SHA-256 are correct",
    ),
    (
        "update.postponed",
        "[update] A code is waiting; {version} is installed once it is used or expired (next try in {minutes} minutes)",
    ),
    (
        "update.installing",
        "[update] Installing {version} and restarting",
    ),
    (
        "update.restarted",
        "[update] {version} is running; {from} exits",
    ),
    (
        "update.rolledBack",
        "[update] {version} rolled back, {from} keeps running: {reason}",
    ),
    (
        "update.startedAfterUpdate",
        "[update] Updated from {from} to {version}",
    ),
    ("update.cli.current", "Installed: {version}"),
    ("update.cli.latest", "Latest release: {version}"),
    ("update.cli.upToDate", "Up to date."),
    (
        "update.cli.available",
        "Update {version} available. Install it with: codehop-companion update",
    ),
    (
        "update.cli.running",
        "The companion is running ({version}, port {port}); asking it to update itself ...",
    ),
    (
        "update.cli.oldCompanion",
        "The running companion cannot update itself (it is older than 2.0). Stop it, then run \"codehop-companion update\" again.",
    ),
    ("update.cli.noAnswer", "the companion did not answer"),
    (
        "update.cli.postponed",
        "Update {version} is downloaded and verified. A code is waiting; the companion installs it as soon as the code is used or expired.",
    ),
    (
        "update.cli.installing",
        "Update {version} is downloaded and verified; the companion restarts ...",
    ),
    ("update.cli.done", "Done: the companion runs {version}."),
    (
        "update.cli.notRestarted",
        "The companion did not report {version} within {seconds} seconds. \"codehop-companion doctor\" and companion.log tell what happened.",
    ),
    (
        "update.cli.downloading",
        "Downloading {name} {version} ({size} bytes) ...",
    ),
    (
        "update.cli.verified",
        "Signature, size and SHA-256 are correct.",
    ),
    (
        "update.cli.installedFiles",
        "Installed {version}: {path}. It runs from the next start of the companion.",
    ),
    ("update.cli.failed", "Update failed: {reason}"),
    (
        "cli.usage",
        "Usage: codehop-companion [run [--log]] | setup [tokens|gmail|outlook|phone] | doctor | update [--check] | autostart install|remove [--what-if]",
    ),
];

pub(crate) static DE: &[(&str, &str)] = &[
    ("common.yes", "ja"),
    ("common.no", "nein"),
    ("common.missing", "FEHLT"),
    ("common.skipped", "Übersprungen."),
    ("prompt.yesNoDefaultYes", "[J/n]"),
    ("prompt.yesNoDefaultNo", "[j/N]"),
    ("state.starting", "startet"),
    ("state.connecting", "verbindet"),
    ("state.disconnected", "getrennt"),
    ("state.missing", "fehlt"),
    ("state.idle", "bereit (IDLE)"),
    ("state.ready", "bereit"),
    ("state.fast", "schnell (Code-Feld offen)"),
    ("state.error", "Fehler"),
    ("index.gmailNotSetUp", "[gmail] nicht eingerichtet"),
    ("index.outlookNotSetUp", "[outlook] nicht eingerichtet"),
    (
        "index.nudge",
        "[nudge] Code-Feld auf {host} – Postfächer werden jetzt schnell abgefragt",
    ),
    ("index.config", "Konfiguration: {path}"),
    ("index.ingestError", "[ingest] Fehler:"),
    (
        "ingest.code",
        "[code] {source} {sender} -> {code} (Domains: {domains}, auto: {auto})",
    ),
    (
        "services.localUnreadable",
        "[services] services.local.json konnte nicht gelesen werden:",
    ),
    (
        "services.localEntriesSkipped",
        "[services] services.local.json: {count} Einträge ohne id, name oder mit fehlerhafter Liste wurden ignoriert",
    ),
    ("server.error", "[server] Fehler:"),
    ("server.tooLarge", "Anfrage zu groß"),
    (
        "server.listening",
        "[server] läuft auf http://{host}:{port}",
    ),
    ("server.wsConnected", "[ws] {client} verbunden"),
    ("server.wsDisconnected", "[ws] {client} getrennt"),
    ("server.wsError", "[ws] {client} Fehler: {message}"),
    (
        "server.portInUse",
        "[server] Port {port} ist schon belegt; läuft der Companion bereits? (codehop-companion doctor)",
    ),
    ("gmail.error", "[{name}] Fehler: {message}"),
    (
        "gmail.retry",
        "[{name}] Neue Mail nicht ladbar ({message}); neuer Versuch gleich",
    ),
    (
        "gmail.skipped",
        "[{name}] Mail nach mehreren Versuchen übersprungen: {message}",
    ),
    (
        "gmail.folderMissing",
        "Ordner {folder} nicht per IMAP sichtbar (Gmail > Einstellungen > Labels > \"In IMAP anzeigen\")",
    ),
    ("gmail.connected", "[{name}] verbunden: {path}"),
    (
        "gmail.authFailed",
        "Anmeldung fehlgeschlagen – App-Passwort prüfen (wird bei Passwortänderung ungültig)",
    ),
    (
        "outlook.notSignedIn",
        "Nicht angemeldet – \"codehop-companion setup\" ausführen",
    ),
    (
        "outlook.throttled",
        "Microsoft drosselt ({status}), warte {seconds}s",
    ),
    ("outlook.headersError", "[outlook] Kopfzeilen:"),
    (
        "outlook.loginExpired",
        "Anmeldung abgelaufen – \"codehop-companion setup outlook\" ausführen",
    ),
    ("setup.title", "{app} – Einrichtung"),
    ("setup.config", "Konfiguration: {path}"),
    ("setup.askGmail", "Gmail einrichten?"),
    ("setup.askOutlook", "Outlook/Hotmail einrichten?"),
    ("setup.askPhone", "Android-Handy koppeln?"),
    (
        "setup.done",
        "Fertig. Starten mit:  codehop-companion   (oder Autostart: codehop-companion autostart install)",
    ),
    (
        "setup.autoUpdate",
        "Der Companion aktualisiert sich selbst aus den signierten GitHub-Releases (eine Prüfung am Tag). Abschalten: \"autoUpdate\": false in config.json eintragen.",
    ),
    ("setup.tokens.title", "=== Chrome-Erweiterung ==="),
    (
        "setup.tokens.extensionToken",
        "Erweiterungs-Token (in den Einstellungen der Erweiterung eintragen):",
    ),
    ("setup.tokens.port", "Port: {port}"),
    ("setup.gmail.title", "=== Gmail ==="),
    (
        "setup.gmail.needAppPassword",
        "Du brauchst ein App-Passwort (Bestätigung in zwei Schritten muss an sein):",
    ),
    (
        "setup.gmail.appPasswordLink",
        "  https://myaccount.google.com/apppasswords  -> Name z. B. \"Codehop\" -> 16 Zeichen kopieren",
    ),
    ("setup.gmail.address", "Gmail-Adresse{current}: "),
    (
        "setup.gmail.password",
        "App-Passwort (wird verschlüsselt gespeichert): ",
    ),
    (
        "setup.gmail.ok",
        "OK: Gmail verbunden. Alle Nachrichten: {all} · Spam: {spam}",
    ),
    (
        "setup.gmail.showInImap",
        "  -> In Gmail: Einstellungen > Labels > bei \"Alle Nachrichten\" und \"Spam\" \"In IMAP anzeigen\" anhaken.",
    ),
    (
        "setup.gmail.failed",
        "Fehler: Anmeldung fehlgeschlagen: {message}",
    ),
    (
        "setup.outlook.title",
        "=== Outlook / Hotmail (Microsoft-Konto) ===",
    ),
    (
        "setup.outlook.intro",
        "Microsoft erlaubt das Lesen nur über eine eigene (kostenlose) App-Registrierung. Einmalig ~5 Minuten:",
    ),
    (
        "setup.outlook.step1",
        "  1. https://entra.microsoft.com mit deinem Microsoft-Konto öffnen",
    ),
    (
        "setup.outlook.step1a",
        "     (Falls \"Microsoft Services\" als Verzeichnis angezeigt wird: kostenloses Azure-Konto anlegen,",
    ),
    (
        "setup.outlook.step1b",
        "      dann gibt es ein eigenes \"Standardverzeichnis\".)",
    ),
    (
        "setup.outlook.step2",
        "  2. App-Registrierungen > Neue Registrierung",
    ),
    (
        "setup.outlook.step2a",
        "     Name: Codehop · Kontotypen: \"Nur persönliche Microsoft-Konten\"",
    ),
    (
        "setup.outlook.step2b",
        "     Umleitungs-URI: \"Öffentlicher Client/nativ\" -> http://localhost",
    ),
    (
        "setup.outlook.step3",
        "  3. Authentifizierung > \"Öffentliche Clientflows zulassen\" = Ja",
    ),
    (
        "setup.outlook.step4",
        "  4. API-Berechtigungen > Microsoft Graph > Delegiert: Mail.Read, offline_access",
    ),
    (
        "setup.outlook.step5",
        "  5. \"Anwendungs-ID (Client)\" kopieren",
    ),
    ("setup.outlook.clientId", "Anwendungs-ID{current}: "),
    (
        "setup.outlook.badClientId",
        "Das sieht nicht wie eine Anwendungs-ID aus (Format xxxxxxxx-xxxx-...).",
    ),
    (
        "setup.outlook.signIn",
        "Jetzt im Browserfenster anmelden, das sich öffnet (falls keins aufgeht, diese Adresse öffnen):",
    ),
    (
        "setup.outlook.ok",
        "OK: Angemeldet als {user}. Die Anmeldung bleibt verschlüsselt gespeichert.",
    ),
    (
        "setup.outlook.failed",
        "Fehler: Anmeldung fehlgeschlagen: {message}",
    ),
    (
        "setup.outlook.hintPersonal",
        "  -> Bei der Registrierung \"Nur persönliche Microsoft-Konten\" wählen.",
    ),
    (
        "setup.outlook.hintPublicClient",
        "  -> \"Öffentliche Clientflows zulassen\" auf Ja stellen.",
    ),
    (
        "setup.outlook.browserDone",
        "Angemeldet. Du kannst dieses Fenster schließen und zu Codehop zurückkehren.",
    ),
    (
        "setup.outlook.browserFailed",
        "Die Anmeldung hat nicht geklappt. Schließe dieses Fenster und versuche es in Codehop noch einmal.",
    ),
    ("setup.phone.title", "=== Android-Handy ==="),
    (
        "setup.phone.whichAddress",
        "Welche Adresse erreicht das Handy? [1]: ",
    ),
    (
        "setup.phone.noAddress",
        "Keine Heimnetz- oder Tailscale-Adresse auf diesem PC gefunden. Die App koppelt nur mit privaten LAN-Adressen (192.168.x, 10.x, 172.16-31.x) oder Tailscale (100.64-127.x). Verbinde den PC mit dem Heimnetz oder Tailscale und starte dann: codehop-companion setup phone",
    ),
    (
        "setup.phone.badPairing",
        "Fehler: Die App würde einen Kopplungslink für {url} ablehnen. Prüfe \"port\" (1-65535) und \"tokens.phone\" (mindestens 16 Zeichen, keine Leerzeichen) in der Konfigurationsdatei.",
    ),
    (
        "setup.phone.serverAddress",
        "Server-Adresse für die App: {url}",
    ),
    ("setup.phone.token", "Handy-Token: {token}"),
    (
        "setup.phone.usbFound",
        "Handy per USB gefunden ({device}). App jetzt automatisch koppeln?",
    ),
    (
        "setup.phone.paired",
        "OK: Kopplungsdaten an die App geschickt.",
    ),
    (
        "setup.phone.adbFailed",
        "Fehler: adb-Kopplung fehlgeschlagen: {message}",
    ),
    (
        "setup.phone.manual",
        "In der App unter \"Verbindung\" Adresse und Token eintragen.",
    ),
    (
        "setup.phone.firewall",
        "Damit das Handy den PC erreicht, braucht Windows eine Firewall-Freigabe (nur privates Netz).",
    ),
    ("setup.phone.adminShell", "PowerShell als Administrator:"),
    (
        "setup.phone.legacyRule",
        "  (Eine alte Regel \"{rule}\" entfernen:  Remove-NetFirewallRule -DisplayName \"{rule}\")",
    ),
    ("doctor.title", "{app}-Doktor – Selbsttest, ändert nichts"),
    ("doctor.summary", "{ok} OK, {warn} WARN, {fail} FAIL"),
    ("doctor.hint", "Lösung: {hint}"),
    (
        "doctor.crashed",
        "Der Selbsttest ist mit einem Fehler abgebrochen:",
    ),
    (
        "doctor.windowsOnly",
        "{check}: übersprungen, nur unter Windows",
    ),
    ("doctor.unreachable", "{host} nicht erreichbar"),
    (
        "doctor.unreachableHint",
        "Internetverbindung, Proxy oder eine Firewall prüfen, die ausgehende Verbindungen sperrt",
    ),
    ("doctor.config.ok", "Konfiguration gefunden: {path}"),
    ("doctor.config.missing", "Keine Konfiguration unter {path}"),
    (
        "doctor.config.missingHint",
        "Einmal \"codehop-companion setup\" ausführen",
    ),
    (
        "doctor.config.invalid",
        "Die Konfiguration ist nicht lesbar: {path}",
    ),
    (
        "doctor.config.invalidHint",
        "JSON korrigieren, oder die Datei umbenennen und \"codehop-companion setup\" erneut ausführen",
    ),
    (
        "doctor.config.badPort",
        "Port {port} in der Konfiguration ist kein gültiger Port",
    ),
    (
        "doctor.config.badPortHint",
        "\"port\" in config.json auf eine Zahl von 1024 bis 65535 setzen (Standard 47823)",
    ),
    ("doctor.token.extensionOk", "Erweiterungs-Token vorhanden"),
    ("doctor.token.extensionMissing", "Kein Erweiterungs-Token"),
    ("doctor.token.phoneOk", "Handy-Token vorhanden"),
    (
        "doctor.token.phoneMissing",
        "Kein Handy-Token (nur für die Android-App oder eine SMS-Weiterleitung nötig)",
    ),
    (
        "doctor.token.hint",
        "Den Companion einmal starten (\"codehop-companion\"): er legt fehlende Tokens an",
    ),
    (
        "doctor.secrets.ok",
        "Gespeicherte Geheimnisse lassen sich mit DPAPI entschlüsseln",
    ),
    (
        "doctor.secrets.none",
        "Keine gespeicherten Geheimnisse (keine nötig)",
    ),
    (
        "doctor.secrets.missing",
        "Gmail ist eingeschaltet, aber es sind keine Geheimnisse gespeichert",
    ),
    (
        "doctor.secrets.fail",
        "Gespeicherte Geheimnisse lassen sich nicht mit DPAPI entschlüsseln",
    ),
    (
        "doctor.secrets.failHint",
        "Sie gehören einem anderen Windows-Benutzer oder wurden von einem anderen PC kopiert: \"codehop-companion setup\" erneut ausführen",
    ),
    ("doctor.gmail.off", "Gmail nicht eingerichtet"),
    (
        "doctor.gmail.incomplete",
        "Gmail ist eingeschaltet, aber Adresse oder App-Passwort fehlen",
    ),
    (
        "doctor.gmail.hint",
        "\"codehop-companion setup gmail\" ausführen",
    ),
    (
        "doctor.gmail.ok",
        "Gmail: {host} erreichbar (Anmeldung nicht geprüft)",
    ),
    ("doctor.outlook.off", "Outlook nicht eingerichtet"),
    (
        "doctor.outlook.noClient",
        "Outlook ist eingeschaltet, aber die Anwendungs-ID fehlt oder ist ungültig",
    ),
    ("doctor.outlook.notSignedIn", "Outlook: nicht angemeldet"),
    (
        "doctor.outlook.hint",
        "\"codehop-companion setup outlook\" ausführen",
    ),
    (
        "doctor.outlook.ok",
        "Outlook: angemeldet, {host} erreichbar (Token-Erneuerung nicht geprüft)",
    ),
    (
        "doctor.port.ok",
        "Companion antwortet auf {host}:{port} ({scope})",
    ),
    ("doctor.port.scopeLocal", "nur dieser PC"),
    ("doctor.port.scopeLan", "dieser PC und das Netzwerk"),
    (
        "doctor.port.mismatch",
        "Companion lauscht auf {actual}, laut Konfiguration aber auf {host}",
    ),
    (
        "doctor.port.mismatchHint",
        "Companion neu starten, damit er die aktuelle Konfiguration verwendet",
    ),
    (
        "doctor.port.foreign",
        "Port {port} wird von einem anderen Programm belegt",
    ),
    (
        "doctor.port.foreignHint",
        "Das Programm beenden, oder in config.json einen anderen \"port\" setzen und Erweiterung und Handy neu koppeln",
    ),
    ("doctor.port.down", "Companion läuft nicht auf Port {port}"),
    (
        "doctor.port.downHint",
        "Mit \"codehop-companion\" starten, oder den Autostart mit \"codehop-companion autostart install\" einrichten",
    ),
    ("doctor.task.check", "Autostart-Aufgabe"),
    (
        "doctor.task.ok",
        "Autostart-Aufgabe \"{name}\" eingerichtet",
    ),
    ("doctor.task.missing", "Keine Autostart-Aufgabe \"{name}\""),
    (
        "doctor.task.missingHint",
        "\"codehop-companion autostart install\" startet den Companion bei jeder Windows-Anmeldung (optional)",
    ),
    (
        "doctor.task.legacyGone",
        "Alte Autostart-Aufgabe \"{name}\" ist entfernt",
    ),
    (
        "doctor.task.legacyPresent",
        "Alte Autostart-Aufgabe \"{name}\" ist noch eingerichtet",
    ),
    (
        "doctor.task.legacyHint",
        "\"codehop-companion autostart install\" ersetzt sie durch die Aufgabe \"{name}\"",
    ),
    ("doctor.firewall.check", "Firewall-Regel"),
    (
        "doctor.firewall.local",
        "Firewall-Regel nicht nötig: nur dieser PC kann sich verbinden (host {host})",
    ),
    ("doctor.firewall.ok", "Firewall-Regel \"{name}\" vorhanden"),
    (
        "doctor.firewall.disabled",
        "Firewall-Regel \"{name}\" ist ausgeschaltet",
    ),
    (
        "doctor.firewall.disabledHint",
        "In der Windows Defender Firewall unter \"Eingehende Regeln\" einschalten",
    ),
    (
        "doctor.firewall.legacy",
        "Firewall-Regel hat noch den alten Namen \"{legacy}\"",
    ),
    (
        "doctor.firewall.legacyToo",
        "Firewall-Regel \"{name}\" vorhanden, die alte Regel \"{legacy}\" aber auch",
    ),
    (
        "doctor.firewall.legacyHint",
        "\"codehop-companion autostart install\" in einer Administrator-PowerShell ausführen: danach gibt es nur noch \"{name}\"",
    ),
    (
        "doctor.firewall.missing",
        "Keine Firewall-Regel \"{name}\": das Handy erreicht diesen PC eventuell nicht",
    ),
    (
        "doctor.firewall.addHint",
        "PowerShell als Administrator: New-NetFirewallRule -DisplayName \"{name}\" -Direction Inbound -Protocol TCP -LocalPort {port} -Profile Private -Action Allow",
    ),
    (
        "doctor.firewall.unknown",
        "Die Firewall-Regeln konnten nicht gelesen werden",
    ),
    ("doctor.version.ok", "Codehop-Companion {version}"),
    ("doctor.update.check", "Automatische Updates"),
    (
        "doctor.update.off",
        "Automatische Updates sind aus (\"autoUpdate\": false in config.json)",
    ),
    (
        "doctor.update.never",
        "Automatische Updates an, noch keine Prüfung (die erste läuft einige Minuten nach dem Start)",
    ),
    (
        "doctor.update.current",
        "Automatische Updates an, {version} ist die neueste Version (geprüft {time})",
    ),
    (
        "doctor.update.pending",
        "Update {version} gefunden (geprüft {time}); es wird installiert, sobald kein Code mehr wartet",
    ),
    (
        "doctor.update.failed",
        "Letzte Update-Prüfung fehlgeschlagen ({time}): {reason}",
    ),
    (
        "doctor.update.failedHint",
        "\"codehop-companion update\" ausführen, um es jetzt erneut zu versuchen; Einzelheiten stehen im Protokoll (companion.log)",
    ),
    (
        "doctor.update.rolledBack",
        "Update {version} ist nicht gestartet und wurde zurückgenommen; es wird nicht noch einmal automatisch installiert",
    ),
    (
        "update.noWriteAccess",
        "[update] Automatische Updates brauchen Schreibrechte für {dir}; es werden keine Updates installiert",
    ),
    (
        "update.stateFailed",
        "[update] {path} kann nicht geschrieben werden: {message}",
    ),
    (
        "update.rateLimited",
        "[update] GitHub bittet um eine Pause; nächste Prüfung nach {time}",
    ),
    ("update.failed", "[update] Update fehlgeschlagen: {reason}"),
    (
        "update.current",
        "[update] {version} ist die neueste Version",
    ),
    (
        "update.skipRolledBack",
        "[update] {version} wurde schon einmal zurückgenommen und wird nicht noch einmal automatisch installiert",
    ),
    (
        "update.available",
        "[update] Version {version} gefunden, wird geladen",
    ),
    (
        "update.verified",
        "[update] {version} geladen; Signatur, Größe und SHA-256 stimmen",
    ),
    (
        "update.postponed",
        "[update] Ein Code wartet; {version} wird installiert, sobald er benutzt oder abgelaufen ist (nächster Versuch in {minutes} Minuten)",
    ),
    (
        "update.installing",
        "[update] {version} wird installiert, der Companion startet neu",
    ),
    (
        "update.restarted",
        "[update] {version} läuft; {from} beendet sich",
    ),
    (
        "update.rolledBack",
        "[update] {version} zurückgenommen, {from} läuft weiter: {reason}",
    ),
    (
        "update.startedAfterUpdate",
        "[update] Aktualisiert von {from} auf {version}",
    ),
    ("update.cli.current", "Installiert: {version}"),
    ("update.cli.latest", "Neueste Version: {version}"),
    ("update.cli.upToDate", "Auf dem neuesten Stand."),
    (
        "update.cli.available",
        "Update {version} verfügbar. Installieren mit: codehop-companion update",
    ),
    (
        "update.cli.running",
        "Der Companion läuft ({version}, Port {port}); er wird gebeten, sich selbst zu aktualisieren ...",
    ),
    (
        "update.cli.oldCompanion",
        "Der laufende Companion kann sich nicht selbst aktualisieren (er ist älter als 2.0). Ihn beenden und \"codehop-companion update\" erneut ausführen.",
    ),
    ("update.cli.noAnswer", "der Companion hat nicht geantwortet"),
    (
        "update.cli.postponed",
        "Update {version} ist geladen und geprüft. Ein Code wartet; der Companion installiert es, sobald der Code benutzt oder abgelaufen ist.",
    ),
    (
        "update.cli.installing",
        "Update {version} ist geladen und geprüft; der Companion startet neu ...",
    ),
    (
        "update.cli.done",
        "Fertig: der Companion läuft mit {version}.",
    ),
    (
        "update.cli.notRestarted",
        "Der Companion hat sich nicht innerhalb von {seconds} Sekunden mit {version} gemeldet. \"codehop-companion doctor\" und companion.log zeigen, was passiert ist.",
    ),
    (
        "update.cli.downloading",
        "{name} {version} wird geladen ({size} Bytes) ...",
    ),
    (
        "update.cli.verified",
        "Signatur, Größe und SHA-256 stimmen.",
    ),
    (
        "update.cli.installedFiles",
        "{version} installiert: {path}. Es läuft ab dem nächsten Start des Companions.",
    ),
    ("update.cli.failed", "Update fehlgeschlagen: {reason}"),
    (
        "cli.usage",
        "Aufruf: codehop-companion [run [--log]] | setup [tokens|gmail|outlook|phone] | doctor | update [--check] | autostart install|remove [--what-if]",
    ),
];
