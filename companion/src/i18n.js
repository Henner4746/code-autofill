'use strict';

// User-facing strings of the companion: English by default, German when the system locale is German.
// CODEHOP_LANG=en|de overrides the system locale. Placeholders look like {name}.
// Log strings never carry a full code or any message text: see redactCode() in ingest.js.

const STRINGS = {
  en: {
    'common.yes': 'yes',
    'common.no': 'no',
    'common.missing': 'MISSING',
    'common.skipped': 'Skipped.',
    'prompt.yesNoDefaultYes': '[Y/n]',
    'prompt.yesNoDefaultNo': '[y/N]',

    'state.starting': 'starting',
    'state.connecting': 'connecting',
    'state.disconnected': 'disconnected',
    'state.missing': 'missing',
    'state.idle': 'ready (IDLE)',
    'state.ready': 'ready',
    'state.fast': 'fast (code field open)',
    'state.error': 'error',

    'index.gmailNotSetUp': '[gmail] not set up',
    'index.outlookNotSetUp': '[outlook] not set up',
    'index.nudge': '[nudge] Code field on {host} - polling the mailboxes fast now',
    'index.config': 'Configuration: {path}',
    'index.ingestError': '[ingest] Error:',

    'ingest.code': '[code] {source} {sender} -> {code} (domains: {domains}, auto: {auto})',

    'server.error': '[server] Error:',
    'server.tooLarge': 'request body too large',
    'server.listening': '[server] running on http://{host}:{port}',
    'server.wsConnected': '[ws] {client} connected',
    'server.wsDisconnected': '[ws] {client} disconnected',

    'gmail.error': '[{name}] Error: {message}',
    'gmail.folderMissing': 'Folder {folder} is not visible over IMAP (Gmail > Settings > Labels > "Show in IMAP")',
    'gmail.connected': '[{name}] connected: {path}',
    'gmail.authFailed': 'Sign-in failed - check the app password (it stops working when the Google password changes)',

    'outlook.notSignedIn': 'Not signed in - run "npm run setup"',
    'outlook.throttled': 'Microsoft is throttling ({status}), waiting {seconds}s',
    'outlook.headersError': '[outlook] Headers:',
    'outlook.loginExpired': 'Sign-in expired - run "npm run setup -- outlook"',

    'setup.title': '{app} - setup',
    'setup.config': 'Configuration: {path}',
    'setup.askGmail': 'Set up Gmail?',
    'setup.askOutlook': 'Set up Outlook/Hotmail?',
    'setup.askPhone': 'Pair an Android phone?',
    'setup.done': 'Done. Start with:  npm start   (or autostart: npm run autostart)',

    'setup.tokens.title': '=== Chrome extension ===',
    'setup.tokens.extensionToken': 'Extension token (enter it in the extension settings):',
    'setup.tokens.port': 'Port: {port}',

    'setup.gmail.title': '=== Gmail ===',
    'setup.gmail.needAppPassword': 'You need an app password (2-Step Verification must be on):',
    'setup.gmail.appPasswordLink': '  https://myaccount.google.com/apppasswords  -> name e.g. "Codehop" -> copy the 16 characters',
    'setup.gmail.address': 'Gmail address{current}: ',
    'setup.gmail.password': 'App password (stored encrypted): ',
    'setup.gmail.ok': 'OK: Gmail connected. All Mail: {all} - Spam: {spam}',
    'setup.gmail.showInImap': '  -> In Gmail: Settings > Labels > tick "Show in IMAP" for "All Mail" and "Spam".',
    'setup.gmail.failed': 'Error: sign-in failed: {message}',

    'setup.outlook.title': '=== Outlook / Hotmail (Microsoft account) ===',
    'setup.outlook.intro': 'Microsoft only allows reading mail through your own (free) app registration. Once, about 5 minutes:',
    'setup.outlook.step1': '  1. Open https://entra.microsoft.com with your Microsoft account',
    'setup.outlook.step1a': '     (If "Microsoft Services" is shown as the directory: create a free Azure account,',
    'setup.outlook.step1b': '      then you get your own "Default Directory".)',
    'setup.outlook.step2': '  2. App registrations > New registration',
    'setup.outlook.step2a': '     Name: Codehop - Account types: "Personal Microsoft accounts only"',
    'setup.outlook.step2b': '     Redirect URI: "Public client/native" -> http://localhost',
    'setup.outlook.step3': '  3. Authentication > "Allow public client flows" = Yes',
    'setup.outlook.step4': '  4. API permissions > Microsoft Graph > Delegated: Mail.Read, offline_access',
    'setup.outlook.step5': '  5. Copy the "Application (client) ID"',
    'setup.outlook.clientId': 'Application ID{current}: ',
    'setup.outlook.badClientId': 'That does not look like an application ID (format xxxxxxxx-xxxx-...).',
    'setup.outlook.signIn': 'Now sign in (enter the code below on the page that is shown):',
    'setup.outlook.ok': 'OK: Signed in as {user}. The sign-in stays stored encrypted.',
    'setup.outlook.failed': 'Error: sign-in failed: {message}',
    'setup.outlook.hintPersonal': '  -> Choose "Personal Microsoft accounts only" in the registration.',
    'setup.outlook.hintPublicClient': '  -> Set "Allow public client flows" to Yes.',

    'setup.phone.title': '=== Android phone ===',
    'setup.phone.whichAddress': 'Which address can the phone reach? [1]: ',
    'setup.phone.serverAddress': 'Server address for the app: {url}',
    'setup.phone.token': 'Phone token: {token}',
    'setup.phone.usbFound': 'Phone found over USB ({device}). Pair the app automatically now?',
    'setup.phone.paired': 'OK: Pairing data sent to the app.',
    'setup.phone.adbFailed': 'Error: adb pairing failed: {message}',
    'setup.phone.manual': 'In the app, enter the address and token under "Connection".',
    'setup.phone.firewall': 'For the phone to reach the PC, Windows needs a firewall rule (private network only).',
    'setup.phone.adminShell': 'PowerShell as administrator:',
    'setup.phone.legacyRule': '  (Remove an old rule "{rule}":  Remove-NetFirewallRule -DisplayName "{rule}")',
  },

  de: {
    'common.yes': 'ja',
    'common.no': 'nein',
    'common.missing': 'FEHLT',
    'common.skipped': 'Übersprungen.',
    'prompt.yesNoDefaultYes': '[J/n]',
    'prompt.yesNoDefaultNo': '[j/N]',

    'state.starting': 'startet',
    'state.connecting': 'verbindet',
    'state.disconnected': 'getrennt',
    'state.missing': 'fehlt',
    'state.idle': 'bereit (IDLE)',
    'state.ready': 'bereit',
    'state.fast': 'schnell (Code-Feld offen)',
    'state.error': 'Fehler',

    'index.gmailNotSetUp': '[gmail] nicht eingerichtet',
    'index.outlookNotSetUp': '[outlook] nicht eingerichtet',
    'index.nudge': '[nudge] Code-Feld auf {host} – Postfächer werden jetzt schnell abgefragt',
    'index.config': 'Konfiguration: {path}',
    'index.ingestError': '[ingest] Fehler:',

    'ingest.code': '[code] {source} {sender} -> {code} (Domains: {domains}, auto: {auto})',

    'server.error': '[server] Fehler:',
    'server.tooLarge': 'Anfrage zu groß',
    'server.listening': '[server] läuft auf http://{host}:{port}',
    'server.wsConnected': '[ws] {client} verbunden',
    'server.wsDisconnected': '[ws] {client} getrennt',

    'gmail.error': '[{name}] Fehler: {message}',
    'gmail.folderMissing': 'Ordner {folder} nicht per IMAP sichtbar (Gmail > Einstellungen > Labels > "In IMAP anzeigen")',
    'gmail.connected': '[{name}] verbunden: {path}',
    'gmail.authFailed': 'Anmeldung fehlgeschlagen – App-Passwort prüfen (wird bei Passwortänderung ungültig)',

    'outlook.notSignedIn': 'Nicht angemeldet – "npm run setup" ausführen',
    'outlook.throttled': 'Microsoft drosselt ({status}), warte {seconds}s',
    'outlook.headersError': '[outlook] Kopfzeilen:',
    'outlook.loginExpired': 'Anmeldung abgelaufen – "npm run setup -- outlook" ausführen',

    'setup.title': '{app} – Einrichtung',
    'setup.config': 'Konfiguration: {path}',
    'setup.askGmail': 'Gmail einrichten?',
    'setup.askOutlook': 'Outlook/Hotmail einrichten?',
    'setup.askPhone': 'Android-Handy koppeln?',
    'setup.done': 'Fertig. Starten mit:  npm start   (oder Autostart: npm run autostart)',

    'setup.tokens.title': '=== Chrome-Erweiterung ===',
    'setup.tokens.extensionToken': 'Erweiterungs-Token (in den Einstellungen der Erweiterung eintragen):',
    'setup.tokens.port': 'Port: {port}',

    'setup.gmail.title': '=== Gmail ===',
    'setup.gmail.needAppPassword': 'Du brauchst ein App-Passwort (Bestätigung in zwei Schritten muss an sein):',
    'setup.gmail.appPasswordLink': '  https://myaccount.google.com/apppasswords  -> Name z. B. "Codehop" -> 16 Zeichen kopieren',
    'setup.gmail.address': 'Gmail-Adresse{current}: ',
    'setup.gmail.password': 'App-Passwort (wird verschlüsselt gespeichert): ',
    'setup.gmail.ok': 'OK: Gmail verbunden. Alle Nachrichten: {all} · Spam: {spam}',
    'setup.gmail.showInImap': '  -> In Gmail: Einstellungen > Labels > bei "Alle Nachrichten" und "Spam" "In IMAP anzeigen" anhaken.',
    'setup.gmail.failed': 'Fehler: Anmeldung fehlgeschlagen: {message}',

    'setup.outlook.title': '=== Outlook / Hotmail (Microsoft-Konto) ===',
    'setup.outlook.intro': 'Microsoft erlaubt das Lesen nur über eine eigene (kostenlose) App-Registrierung. Einmalig ~5 Minuten:',
    'setup.outlook.step1': '  1. https://entra.microsoft.com mit deinem Microsoft-Konto öffnen',
    'setup.outlook.step1a': '     (Falls "Microsoft Services" als Verzeichnis angezeigt wird: kostenloses Azure-Konto anlegen,',
    'setup.outlook.step1b': '      dann gibt es ein eigenes "Standardverzeichnis".)',
    'setup.outlook.step2': '  2. App-Registrierungen > Neue Registrierung',
    'setup.outlook.step2a': '     Name: Codehop · Kontotypen: "Nur persönliche Microsoft-Konten"',
    'setup.outlook.step2b': '     Umleitungs-URI: "Öffentlicher Client/nativ" -> http://localhost',
    'setup.outlook.step3': '  3. Authentifizierung > "Öffentliche Clientflows zulassen" = Ja',
    'setup.outlook.step4': '  4. API-Berechtigungen > Microsoft Graph > Delegiert: Mail.Read, offline_access',
    'setup.outlook.step5': '  5. "Anwendungs-ID (Client)" kopieren',
    'setup.outlook.clientId': 'Anwendungs-ID{current}: ',
    'setup.outlook.badClientId': 'Das sieht nicht wie eine Anwendungs-ID aus (Format xxxxxxxx-xxxx-...).',
    'setup.outlook.signIn': 'Jetzt anmelden (Code unten auf der angezeigten Seite eingeben):',
    'setup.outlook.ok': 'OK: Angemeldet als {user}. Die Anmeldung bleibt verschlüsselt gespeichert.',
    'setup.outlook.failed': 'Fehler: Anmeldung fehlgeschlagen: {message}',
    'setup.outlook.hintPersonal': '  -> Bei der Registrierung "Nur persönliche Microsoft-Konten" wählen.',
    'setup.outlook.hintPublicClient': '  -> "Öffentliche Clientflows zulassen" auf Ja stellen.',

    'setup.phone.title': '=== Android-Handy ===',
    'setup.phone.whichAddress': 'Welche Adresse erreicht das Handy? [1]: ',
    'setup.phone.serverAddress': 'Server-Adresse für die App: {url}',
    'setup.phone.token': 'Handy-Token: {token}',
    'setup.phone.usbFound': 'Handy per USB gefunden ({device}). App jetzt automatisch koppeln?',
    'setup.phone.paired': 'OK: Kopplungsdaten an die App geschickt.',
    'setup.phone.adbFailed': 'Fehler: adb-Kopplung fehlgeschlagen: {message}',
    'setup.phone.manual': 'In der App unter "Verbindung" Adresse und Token eintragen.',
    'setup.phone.firewall': 'Damit das Handy den PC erreicht, braucht Windows eine Firewall-Freigabe (nur privates Netz).',
    'setup.phone.adminShell': 'PowerShell als Administrator:',
    'setup.phone.legacyRule': '  (Eine alte Regel "{rule}" entfernen:  Remove-NetFirewallRule -DisplayName "{rule}")',
  },
};

const SUPPORTED = Object.keys(STRINGS);
const DEFAULT_LANG = 'en';

function systemLocale() {
  try {
    return Intl.DateTimeFormat().resolvedOptions().locale || '';
  } catch {
    return '';
  }
}

/** Language code from CODEHOP_LANG, else from the system locale; anything unsupported falls back to English. */
function detectLang({ env = process.env, locale = systemLocale() } = {}) {
  for (const candidate of [env.CODEHOP_LANG, locale]) {
    const base = String(candidate || '').trim().toLowerCase().split(/[-_.]/)[0];
    if (SUPPORTED.includes(base)) return base;
  }
  return DEFAULT_LANG;
}

let current = detectLang();

function setLang(lang) {
  current = SUPPORTED.includes(lang) ? lang : DEFAULT_LANG;
  return current;
}

function getLang() {
  return current;
}

/** Locale tag for timestamps in the log (24-hour clock in both languages). */
function timeLocale() {
  return current === 'de' ? 'de-DE' : 'en-GB';
}

/** Looks up a string in the current language (English as fallback) and fills {placeholders}. */
function t(key, params = {}) {
  const s = (STRINGS[current] && STRINGS[current][key]) ?? STRINGS[DEFAULT_LANG][key] ?? key;
  return s.replace(/\{(\w+)\}/g, (m, name) => (Object.prototype.hasOwnProperty.call(params, name) ? String(params[name]) : m));
}

module.exports = { STRINGS, SUPPORTED, DEFAULT_LANG, detectLang, setLang, getLang, timeLocale, t };
