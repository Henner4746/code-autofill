'use strict';

// The extension checks mail senders with codehop-core's parser (wasm/, through lib/core.js), the same one the
// companion uses. Every shared case in companion/test/fixtures/mailauth-cases.json must give the same answer here,
// through the binding directly, through the code it builds, and in a service-worker-like context where the module
// is loaded as the worker loads it (classic scripts, asynchronous instantiation, no require).

const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

const EXT = path.join(__dirname, '..');
const FIXTURES = path.join(EXT, '..', 'companion', 'test', 'fixtures', 'mailauth-cases.json');
const { cases } = JSON.parse(fs.readFileSync(FIXTURES, 'utf8'));

const { loadCore, GLUE, WASM } = require('./core-node.js');

const core = loadCore();

test('the shared fixture file has cases', () => {
  assert.ok(cases.length >= 20, `only ${cases.length} cases`);
});

for (const c of cases) {
  test(`mailauth case ${c.id}: ${c.expected ? 'verified' : 'not verified'}`, () => {
    assert.equal(core.senderVerified(c.authResults, c.fromDomain), c.expected, 'senderVerified');
    // The same answer for a mail from that domain whose code was not trusted for another reason
    if (c.fromDomain) {
      const code = core.buildCode({ source: 'gmail', id: c.id, from: `x@${c.fromDomain}`, text: 'Code 482913', receivedAt: 1, authResults: c.authResults });
      if (code.domains.length) assert.equal(code.verified, c.expected, 'buildCode');
    }
  });
}

test('service-worker context (importScripts order, asynchronous init, no require): every case still matches', async () => {
  const ctx = { console, TextEncoder, TextDecoder, WebAssembly, performance };
  ctx.self = ctx;
  vm.createContext(ctx);
  for (const [f, file] of [['wasm/codehop_wasm.js', GLUE], ['lib/core.js', path.join(EXT, 'lib', 'core.js')]]) {
    vm.runInContext(fs.readFileSync(file, 'utf8'), ctx, { filename: f });
  }
  ctx.bytes = fs.readFileSync(WASM);
  await vm.runInContext('self.CACore.init(bytes)', ctx);
  for (const c of cases) {
    const got = vm.runInContext(`self.CACore.senderVerified(${JSON.stringify(c.authResults)}, ${JSON.stringify(c.fromDomain)})`, ctx);
    assert.equal(got, c.expected, c.id);
  }
});

// The old regex check of the extension's pipeline counted these as verified; a spoofed PayPal code must not be auto-submitted
test('spoofed sender headers never make a PayPal-looking code trusted', () => {
  const spoofs = cases.filter((c) => c.id.startsWith('spoof-'));
  assert.ok(spoofs.length >= 2);
  for (const c of spoofs) {
    const code = core.buildCode({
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
