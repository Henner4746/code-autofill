'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const { senderVerified, parseAuthResults } = require('../src/mailauth');

// Shared with the Android app and the extension.
const { cases: CASES } = require(path.join(__dirname, 'fixtures', 'mailauth-cases.json'));

test('fixture covers the required situations', () => {
  const ids = CASES.map((c) => c.id);
  for (const id of ['dmarc-fail', 'dmarc-none', 'gmail-dmarc-pass', 'dkim-pass-unaligned-third-party', 'spoofed-header-added-by-sender']) {
    assert.ok(ids.includes(id), `missing case ${id}`);
  }
  assert.ok(CASES.some((c) => c.authResults.length > 1), 'no case with several Authentication-Results headers');
  assert.equal(new Set(ids).size, ids.length, 'duplicate case id');
});

for (const c of CASES) {
  test(`senderVerified: ${c.id}`, () => {
    assert.equal(senderVerified(c.authResults, c.fromDomain), c.expected);
  });
}

test('parseAuthResults: drops comments and the authserv-id, reads properties', () => {
  const r = parseAuthResults('mx.google.com; spf=pass (google.com: dmarc=pass header.from=x.com) smtp.mailfrom=a@b.com; dmarc=pass (p=NONE) header.from="Example.COM"');
  assert.deepEqual(r, [
    { method: 'spf', result: 'pass', props: { 'smtp.mailfrom': 'a@b.com' } },
    { method: 'dmarc', result: 'pass', props: { 'header.from': 'example.com' } },
  ]);
});

test('parseAuthResults: tolerates garbage', () => {
  assert.deepEqual(parseAuthResults(''), []);
  assert.deepEqual(parseAuthResults(undefined), []);
  assert.deepEqual(parseAuthResults('((( unbalanced'), []);
});
