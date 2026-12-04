'use strict';

// The extension checks mail senders with the same parser as the companion: lib/mailauth.js is generated from
// companion/src/mailauth.js (node scripts/sync-shared.js). Every shared case in
// companion/test/fixtures/mailauth-cases.json must give the same answer here, through lib/mailauth.js directly,
// through lib/pipeline.js, and in a service-worker-like context without Node's require.

const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

const EXT = path.join(__dirname, '..');
const FIXTURES = path.join(EXT, '..', 'companion', 'test', 'fixtures', 'mailauth-cases.json');
const { cases } = JSON.parse(fs.readFileSync(FIXTURES, 'utf8'));

require('../lib/extract.js');
const MA = require('../lib/mailauth.js');
const P = require('../lib/pipeline.js');
const services = P.prepareServices(require('../lib/services.json'));

test('the shared fixture file has cases', () => {
  assert.ok(cases.length >= 20, `only ${cases.length} cases`);
});

for (const c of cases) {
  test(`mailauth case ${c.id}: ${c.expected ? 'verified' : 'not verified'}`, () => {
    assert.equal(MA.senderVerified(c.authResults, c.fromDomain), c.expected, 'lib/mailauth.js');
    assert.equal(P.senderVerified(c.authResults, c.fromDomain), c.expected, 'lib/pipeline.js');
  });
}

test('service-worker context (importScripts order, no require): every case still matches', () => {
  const ctx = { console };
  ctx.self = ctx;
  vm.createContext(ctx);
  for (const f of ['lib/origin.js', 'lib/mailauth.js']) {
    vm.runInContext(fs.readFileSync(path.join(EXT, f), 'utf8'), ctx, { filename: f });
  }
  for (const c of cases) {
    const got = vm.runInContext(`self.CAMailAuth.senderVerified(${JSON.stringify(c.authResults)}, ${JSON.stringify(c.fromDomain)})`, ctx);
    assert.equal(got, c.expected, c.id);
  }
});

test('lib/mailauth.js is the generated copy of companion/src/mailauth.js', () => {
  const src = fs.readFileSync(path.join(EXT, '..', 'companion', 'src', 'mailauth.js'), 'utf8').replace(/\r\n/g, '\n').trimEnd();
  const lib = fs.readFileSync(path.join(EXT, 'lib', 'mailauth.js'), 'utf8').replace(/\r\n/g, '\n');
  assert.ok(lib.startsWith('// GENERATED from companion/src/mailauth.js'));
  assert.ok(lib.includes(src), 'run: node scripts/sync-shared.js');
});

// The old regex check in lib/pipeline.js counted these as verified; a spoofed PayPal code must not be auto-submitted
test('spoofed sender headers never make a PayPal-looking code trusted', () => {
  const spoofs = cases.filter((c) => c.id.startsWith('spoof-'));
  assert.ok(spoofs.length >= 2);
  for (const c of spoofs) {
    const code = P.buildCode(services, {
      source: 'gmail',
      id: c.id,
      from: `service@${c.fromDomain}`,
      subject: 'Ihr Sicherheitscode',
      text: 'Ihr Sicherheitscode lautet 482913',
      receivedAt: Date.now(),
      authResults: c.authResults,
    });
    assert.ok(code, c.id);
    assert.equal(code.verified, false, c.id);
    assert.equal(code.autoSubmit, false, c.id);
  }
});
