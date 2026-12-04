'use strict';

const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const crypto = require('node:crypto');

// Konfiguration + Geheimnisse liegen außerhalb des Repos im Benutzerprofil.
const DATA_DIR = process.env.CODE_AUTOFILL_HOME || path.join(os.homedir(), '.code-autofill');
const CONFIG_PATH = path.join(DATA_DIR, 'config.json');

const DEFAULTS = {
  port: 47823,
  // 127.0.0.1 = nur dieser PC. Für die Handy-App im WLAN: "0.0.0.0" (Zugriff nur mit Token).
  host: '0.0.0.0',
  tokens: { extension: '', phone: '' },
  gmail: { enabled: false, user: '', appPassword: '', mailboxes: ['INBOX', '[Gmail]/Spam'] },
  outlook: { enabled: false, clientId: '', pollSeconds: 20 },
  // Wie lange nach einem "Nudge" (OTP-Feld geöffnet) schnell abgefragt wird
  burst: { seconds: 120, intervalSeconds: 3 },
};

function ensureDir() {
  fs.mkdirSync(DATA_DIR, { recursive: true });
}

function deepMerge(base, extra) {
  const out = Array.isArray(base) ? [...base] : { ...base };
  for (const [k, v] of Object.entries(extra || {})) {
    if (v && typeof v === 'object' && !Array.isArray(v) && base[k] && typeof base[k] === 'object') out[k] = deepMerge(base[k], v);
    else out[k] = v;
  }
  return out;
}

function load() {
  ensureDir();
  let user = {};
  if (fs.existsSync(CONFIG_PATH)) user = JSON.parse(fs.readFileSync(CONFIG_PATH, 'utf8'));
  const cfg = deepMerge(DEFAULTS, user);
  let changed = !fs.existsSync(CONFIG_PATH);
  for (const k of ['extension', 'phone']) {
    if (!cfg.tokens[k]) {
      cfg.tokens[k] = crypto.randomBytes(24).toString('base64url');
      changed = true;
    }
  }
  if (changed) save(cfg);
  return cfg;
}

function save(cfg) {
  ensureDir();
  fs.writeFileSync(CONFIG_PATH, JSON.stringify(cfg, null, 2), { mode: 0o600 });
}

module.exports = { load, save, deepMerge, DEFAULTS, DATA_DIR, CONFIG_PATH };
