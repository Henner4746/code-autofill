'use strict';

const path = require('node:path');
const { PersistenceCreator, DataProtectionScope } = require('@azure/msal-node-extensions');
const { DATA_DIR } = require('./config');

// Geheimnisse (Gmail-App-Passwort, Microsoft-Anmeldung) werden mit Windows DPAPI verschlüsselt –
// nur dieses Windows-Benutzerkonto kann sie wieder lesen.

function persistence(file) {
  return PersistenceCreator.createPersistence({
    cachePath: path.join(DATA_DIR, file),
    dataProtectionScope: DataProtectionScope.CurrentUser,
    serviceName: 'code-autofill',
    accountName: file,
    usePlaintextFileOnLinux: false,
  });
}

async function readSecrets() {
  const p = await persistence('secrets.bin');
  const raw = await p.load();
  return raw ? JSON.parse(raw) : {};
}

async function writeSecrets(patch) {
  const p = await persistence('secrets.bin');
  const cur = JSON.parse((await p.load()) || '{}');
  await p.save(JSON.stringify({ ...cur, ...patch }));
}

module.exports = { readSecrets, writeSecrets, persistence };
