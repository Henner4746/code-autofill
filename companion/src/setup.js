'use strict';

// Einrichtung:  npm run setup            (alles nacheinander)
//               npm run setup -- gmail | outlook | phone | tokens

const readline = require('node:readline');
const os = require('node:os');
const { execFileSync } = require('node:child_process');
const config = require('./config');
const { writeSecrets } = require('./secrets');

// Visible names only. Data dir, keychain entry and the pairing link codeautofill:// stay unchanged.
const APP_NAME = 'Codehop';
const FIREWALL_RULE = 'Codehop companion';
const LEGACY_FIREWALL_RULE = 'Code Autofill';

const log = { info: (...a) => console.log(...a), warn: (...a) => console.warn(...a) };

function ask(q, { hidden = false } = {}) {
  return new Promise((resolve) => {
    const rl = readline.createInterface({ input: process.stdin, output: process.stdout, terminal: true });
    if (hidden) {
      rl._writeToOutput = (s) => {
        if (s.startsWith(q)) rl.output.write(q);
        else rl.output.write('*');
      };
    }
    rl.question(q, (a) => {
      rl.close();
      if (hidden) process.stdout.write('\n');
      resolve(a.trim());
    });
  });
}

async function yes(q, def = true) {
  const a = (await ask(`${q} ${def ? '[J/n]' : '[j/N]'} `)).toLowerCase();
  return a ? a.startsWith('j') || a.startsWith('y') : def;
}

function lanIps() {
  const out = [];
  for (const [name, list] of Object.entries(os.networkInterfaces())) {
    for (const i of list || []) {
      if (i.family === 'IPv4' && !i.internal && !/vethernet|virtualbox|vmware|wsl|hyper-v/i.test(name)) out.push({ name, ip: i.address });
    }
  }
  // Tailscale (100.x) und Heimnetz zuerst
  return out.sort((a, b) => Number(/^192\.168\./.test(b.ip)) - Number(/^192\.168\./.test(a.ip)));
}

function tokens(cfg) {
  console.log('\n=== Chrome-Erweiterung ===');
  console.log('Erweiterungs-Token (in den Einstellungen der Erweiterung eintragen):');
  console.log(`  ${cfg.tokens.extension}`);
  console.log(`Port: ${cfg.port}`);
}

async function gmail(cfg) {
  console.log('\n=== Gmail ===');
  console.log('Du brauchst ein App-Passwort (Bestätigung in zwei Schritten muss an sein):');
  console.log('  https://myaccount.google.com/apppasswords  -> Name z. B. "Codehop" -> 16 Zeichen kopieren');
  const user = await ask(`Gmail-Adresse${cfg.gmail.user ? ` [${cfg.gmail.user}]` : ''}: `) || cfg.gmail.user;
  if (!user) return console.log('Übersprungen.');
  const pw = await ask('App-Passwort (wird verschlüsselt gespeichert): ', { hidden: true });
  if (!pw) return console.log('Übersprungen.');
  await writeSecrets({ gmailAppPassword: pw.replace(/\s+/g, '') });
  cfg.gmail = { ...cfg.gmail, enabled: true, user };
  config.save(cfg);

  // Verbindung testen
  const { ImapFlow } = require('imapflow');
  const c = new ImapFlow({ host: 'imap.gmail.com', port: 993, secure: true, auth: { user, pass: pw.replace(/\s+/g, '') }, logger: false });
  c.on('error', () => {});
  try {
    await c.connect();
    const folders = await c.list();
    const all = folders.find((f) => f.specialUse === '\\All');
    const junk = folders.find((f) => f.specialUse === '\\Junk');
    console.log(`OK: Gmail verbunden. Alle Nachrichten: ${all ? all.path : 'FEHLT'} · Spam: ${junk ? junk.path : 'FEHLT'}`);
    if (!all || !junk) console.log('  -> In Gmail: Einstellungen > Labels > bei "Alle Nachrichten" und "Spam" "In IMAP anzeigen" anhaken.');
    await c.logout();
  } catch (e) {
    console.log(`Fehler: Anmeldung fehlgeschlagen: ${e.responseText || e.message}`);
  }
}

async function outlook(cfg) {
  console.log('\n=== Outlook / Hotmail (Microsoft-Konto) ===');
  console.log('Microsoft erlaubt das Lesen nur über eine eigene (kostenlose) App-Registrierung. Einmalig ~5 Minuten:');
  console.log('  1. https://entra.microsoft.com mit deinem Microsoft-Konto öffnen');
  console.log('     (Falls "Microsoft Services" als Verzeichnis angezeigt wird: kostenloses Azure-Konto anlegen,');
  console.log('      dann gibt es ein eigenes "Standardverzeichnis".)');
  console.log('  2. App-Registrierungen > Neue Registrierung');
  console.log('     Name: Codehop · Kontotypen: "Nur persönliche Microsoft-Konten"');
  console.log('     Umleitungs-URI: "Öffentlicher Client/nativ" -> http://localhost');
  console.log('  3. Authentifizierung > "Öffentliche Clientflows zulassen" = Ja');
  console.log('  4. API-Berechtigungen > Microsoft Graph > Delegiert: Mail.Read, offline_access');
  console.log('  5. "Anwendungs-ID (Client)" kopieren');
  const id = await ask(`Anwendungs-ID${cfg.outlook.clientId ? ` [${cfg.outlook.clientId}]` : ''}: `) || cfg.outlook.clientId;
  if (!id) return console.log('Übersprungen.');
  if (!/^[0-9a-f-]{36}$/i.test(id)) return console.log('Das sieht nicht wie eine Anwendungs-ID aus (Format xxxxxxxx-xxxx-...).');
  cfg.outlook = { ...cfg.outlook, enabled: true, clientId: id };
  config.save(cfg);
  console.log('Jetzt anmelden (Code unten auf der angezeigten Seite eingeben):');
  const { loginInteractive } = require('./sources/outlook');
  try {
    const user = await loginInteractive(id, log);
    console.log(`OK: Angemeldet als ${user}. Die Anmeldung bleibt verschlüsselt gespeichert.`);
  } catch (e) {
    console.log(`Fehler: Anmeldung fehlgeschlagen: ${e.errorMessage || e.message}`);
    if (/AADSTS9002331/.test(e.message)) console.log('  -> Bei der Registrierung "Nur persönliche Microsoft-Konten" wählen.');
    if (/AADSTS7000218|public client/i.test(e.message)) console.log('  -> "Öffentliche Clientflows zulassen" auf Ja stellen.');
  }
}

function adbDevices() {
  try {
    return execFileSync('adb', ['devices'], { encoding: 'utf8' })
      .split('\n')
      .slice(1)
      .map((l) => l.trim().split(/\s+/))
      .filter((p) => p[1] === 'device')
      .map((p) => p[0]);
  } catch {
    return [];
  }
}

async function phone(cfg) {
  console.log('\n=== Android-Handy ===');
  const ips = lanIps();
  ips.forEach((x, i) => console.log(`  ${i + 1}. ${x.ip}  (${x.name})`));
  let ip = ips[0] && ips[0].ip;
  if (ips.length > 1) {
    const n = Number(await ask(`Welche Adresse erreicht das Handy? [1]: `)) || 1;
    ip = ips[n - 1] ? ips[n - 1].ip : ip;
  }
  if (cfg.host === '127.0.0.1') {
    cfg.host = '0.0.0.0';
    config.save(cfg);
  }
  const url = `http://${ip}:${cfg.port}`;
  const link = `codeautofill://pair?url=${encodeURIComponent(url)}&token=${encodeURIComponent(cfg.tokens.phone)}`;
  console.log(`\nServer-Adresse für die App: ${url}`);
  console.log(`Handy-Token: ${cfg.tokens.phone}`);

  const devs = adbDevices();
  if (devs.length && (await yes(`Handy per USB gefunden (${devs[0]}). App jetzt automatisch koppeln?`))) {
    try {
      execFileSync('adb', ['-s', devs[0], 'shell', 'am', 'start', '-a', 'android.intent.action.VIEW', '-d', `'${link}'`], { stdio: 'inherit' });
      console.log('OK: Kopplungsdaten an die App geschickt.');
    } catch (e) {
      console.log('Fehler: adb-Kopplung fehlgeschlagen:', e.message);
    }
  } else {
    console.log('In der App unter "Verbindung" Adresse und Token eintragen.');
  }

  console.log('\nDamit das Handy den PC erreicht, braucht Windows eine Firewall-Freigabe (nur privates Netz).');
  console.log('PowerShell als Administrator:');
  console.log(`  New-NetFirewallRule -DisplayName "${FIREWALL_RULE}" -Direction Inbound -Protocol TCP -LocalPort ${cfg.port} -Profile Private -Action Allow`);
  console.log(`  (Eine alte Regel "${LEGACY_FIREWALL_RULE}" entfernen:  Remove-NetFirewallRule -DisplayName "${LEGACY_FIREWALL_RULE}")`);
}

async function main() {
  const cfg = config.load();
  const what = process.argv[2];
  console.log(`${APP_NAME} – Einrichtung`);
  console.log(`Konfiguration: ${config.CONFIG_PATH}`);
  if (!what || what === 'tokens') tokens(cfg);
  if (what === 'gmail' || (!what && (await yes('\nGmail einrichten?')))) await gmail(cfg);
  if (what === 'outlook' || (!what && (await yes('\nOutlook/Hotmail einrichten?')))) await outlook(cfg);
  if (what === 'phone' || (!what && (await yes('\nAndroid-Handy koppeln?')))) await phone(cfg);
  console.log('\nFertig. Starten mit:  npm start   (oder Autostart: npm run autostart)');
  process.exit(0);
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
