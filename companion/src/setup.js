'use strict';

// Einrichtung:  npm run setup            (alles nacheinander)
//               npm run setup -- gmail | outlook | phone | tokens

const readline = require('node:readline');
const os = require('node:os');
const { execFileSync } = require('node:child_process');
const config = require('./config');
const { writeSecrets } = require('./secrets');
const { t } = require('./i18n');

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
  const a = (await ask(`${q} ${t(def ? 'prompt.yesNoDefaultYes' : 'prompt.yesNoDefaultNo')} `)).toLowerCase();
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
  console.log(`\n${t('setup.tokens.title')}`);
  console.log(t('setup.tokens.extensionToken'));
  console.log(`  ${cfg.tokens.extension}`);
  console.log(t('setup.tokens.port', { port: cfg.port }));
}

async function gmail(cfg) {
  console.log(`\n${t('setup.gmail.title')}`);
  console.log(t('setup.gmail.needAppPassword'));
  console.log(t('setup.gmail.appPasswordLink'));
  const user = (await ask(t('setup.gmail.address', { current: cfg.gmail.user ? ` [${cfg.gmail.user}]` : '' }))) || cfg.gmail.user;
  if (!user) return console.log(t('common.skipped'));
  const pw = await ask(t('setup.gmail.password'), { hidden: true });
  if (!pw) return console.log(t('common.skipped'));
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
    const missing = t('common.missing');
    console.log(t('setup.gmail.ok', { all: all ? all.path : missing, spam: junk ? junk.path : missing }));
    if (!all || !junk) console.log(t('setup.gmail.showInImap'));
    await c.logout();
  } catch (e) {
    console.log(t('setup.gmail.failed', { message: e.responseText || e.message }));
  }
}

async function outlook(cfg) {
  console.log(`\n${t('setup.outlook.title')}`);
  for (const step of ['intro', 'step1', 'step1a', 'step1b', 'step2', 'step2a', 'step2b', 'step3', 'step4', 'step5']) {
    console.log(t(`setup.outlook.${step}`));
  }
  const id = (await ask(t('setup.outlook.clientId', { current: cfg.outlook.clientId ? ` [${cfg.outlook.clientId}]` : '' }))) || cfg.outlook.clientId;
  if (!id) return console.log(t('common.skipped'));
  if (!/^[0-9a-f-]{36}$/i.test(id)) return console.log(t('setup.outlook.badClientId'));
  cfg.outlook = { ...cfg.outlook, enabled: true, clientId: id };
  config.save(cfg);
  console.log(t('setup.outlook.signIn'));
  const { loginInteractive } = require('./sources/outlook');
  try {
    const user = await loginInteractive(id, log);
    console.log(t('setup.outlook.ok', { user }));
  } catch (e) {
    console.log(t('setup.outlook.failed', { message: e.errorMessage || e.message }));
    if (/AADSTS9002331/.test(e.message)) console.log(t('setup.outlook.hintPersonal'));
    if (/AADSTS7000218|public client/i.test(e.message)) console.log(t('setup.outlook.hintPublicClient'));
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
  console.log(`\n${t('setup.phone.title')}`);
  const ips = lanIps();
  ips.forEach((x, i) => console.log(`  ${i + 1}. ${x.ip}  (${x.name})`));
  let ip = ips[0] && ips[0].ip;
  if (ips.length > 1) {
    const n = Number(await ask(t('setup.phone.whichAddress'))) || 1;
    ip = ips[n - 1] ? ips[n - 1].ip : ip;
  }
  if (cfg.host === '127.0.0.1') {
    cfg.host = '0.0.0.0';
    config.save(cfg);
  }
  const url = `http://${ip}:${cfg.port}`;
  const link = `codeautofill://pair?url=${encodeURIComponent(url)}&token=${encodeURIComponent(cfg.tokens.phone)}`;
  console.log(`\n${t('setup.phone.serverAddress', { url })}`);
  console.log(t('setup.phone.token', { token: cfg.tokens.phone }));

  const devs = adbDevices();
  if (devs.length && (await yes(t('setup.phone.usbFound', { device: devs[0] })))) {
    try {
      execFileSync('adb', ['-s', devs[0], 'shell', 'am', 'start', '-a', 'android.intent.action.VIEW', '-d', `'${link}'`], { stdio: 'inherit' });
      console.log(t('setup.phone.paired'));
    } catch (e) {
      console.log(t('setup.phone.adbFailed', { message: e.message }));
    }
  } else {
    console.log(t('setup.phone.manual'));
  }

  console.log(`\n${t('setup.phone.firewall')}`);
  console.log(t('setup.phone.adminShell'));
  console.log(`  New-NetFirewallRule -DisplayName "${FIREWALL_RULE}" -Direction Inbound -Protocol TCP -LocalPort ${cfg.port} -Profile Private -Action Allow`);
  console.log(t('setup.phone.legacyRule', { rule: LEGACY_FIREWALL_RULE }));
}

async function main() {
  const cfg = config.load();
  const what = process.argv[2];
  console.log(t('setup.title', { app: APP_NAME }));
  console.log(t('setup.config', { path: config.CONFIG_PATH }));
  if (!what || what === 'tokens') tokens(cfg);
  if (what === 'gmail' || (!what && (await yes(`\n${t('setup.askGmail')}`)))) await gmail(cfg);
  if (what === 'outlook' || (!what && (await yes(`\n${t('setup.askOutlook')}`)))) await outlook(cfg);
  if (what === 'phone' || (!what && (await yes(`\n${t('setup.askPhone')}`)))) await phone(cfg);
  console.log(`\n${t('setup.done')}`);
  process.exit(0);
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
