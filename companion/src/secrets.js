'use strict';

const path = require('node:path');
const { PersistenceCreator, DataProtectionScope } = require('@azure/msal-node-extensions');
const { DATA_DIR } = require('./config');

// Secrets (Gmail app password, Microsoft sign-in) are encrypted with Windows DPAPI:
// only this Windows user account can read them back.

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
