'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const { extractCode } = require('../src/extract');
const { resolveOrigin } = require('../src/services');
const { CodeStore } = require('../src/store');
const { ingest } = require('../src/ingest');

// Shared with the Android app and the extension: same text, same result everywhere.
const { cases: CASES } = require(path.join(__dirname, 'fixtures', 'extract-cases.json'));
const quiet = { info() {}, warn() {}, error() {} };

test('fixture: enough cases of every kind', () => {
  const count = (tag) => CASES.filter((c) => c.tags.includes(tag)).length;
  assert.ok(CASES.length >= 25, `only ${CASES.length} cases`);
  for (const tag of ['de', 'en', 'webotp', 'finance', 'tan', 'false-positive']) assert.ok(count(tag) > 0, `no "${tag}" case`);
  assert.equal(new Set(CASES.map((c) => c.id)).size, CASES.length, 'duplicate case id');
});

for (const c of CASES) {
  test(`extract: ${c.id}`, () => {
    const r = extractCode(c.text);
    assert.equal(r ? r.code : null, c.expected);
    if (c.originDomain) assert.equal(r.originDomain, c.originDomain);
    else if (r) assert.equal(r.originDomain, undefined);
  });
}

// "tan" cases: even from a trusted, non-finance sender, the payment wording alone must block auto-submit.
for (const c of CASES.filter((x) => x.tags.includes('tan'))) {
  test(`never auto-submitted (payment wording): ${c.id}`, () => {
    const item = ingest(new CodeStore(), { source: 'sms', from: 'Microsoft', text: c.text }, quiet);
    assert.equal(item.code, c.expected);
    assert.ok(item.domains.length > 0, 'sender should be trusted, otherwise the check proves nothing');
    assert.equal(item.autoSubmit, false);
  });
}

// "finance" cases: the sender is a bank or payment service, which is never auto-submitted.
for (const c of CASES.filter((x) => x.tags.includes('finance'))) {
  test(`never auto-submitted (finance sender): ${c.id}`, () => {
    assert.ok(c.from, 'finance case needs a "from" sender');
    const item = ingest(new CodeStore(), { source: 'sms', from: c.from, text: c.text }, quiet);
    assert.equal(item.code, c.expected);
    assert.ok(item.domains.length > 0, `sender "${c.from}" was not recognised`);
    assert.equal(item.autoSubmit, false);
  });
}

test('control: an ordinary code from a trusted sender is auto-submitted', () => {
  const item = ingest(new CodeStore(), { source: 'sms', from: 'Microsoft', text: 'Ihr Microsoft-Sicherheitscode lautet 8312' }, quiet);
  assert.equal(item.autoSubmit, true);
});

test('webotp origin', () => {
  const r = extractCode('Code 112233\n\n@login.example.co.uk #112233');
  assert.equal(r.originDomain, 'login.example.co.uk');
  assert.equal(resolveOrigin({ source: 'sms', originDomain: r.originDomain }).domains[0], 'example.co.uk');
});

test('origin: SMS-Absender Microsoft', () => {
  const o = resolveOrigin({ source: 'sms', from: 'Microsoft', text: 'Code 1234' });
  assert.equal(o.service.id, 'microsoft');
  assert.ok(o.domains.includes('live.com'));
});

test('origin: SMS Nummer, Dienst im Text', () => {
  const o = resolveOrigin({ source: 'sms', from: '+4915112345678', text: 'G-123456 ist dein Google-Bestätigungscode' });
  assert.equal(o.service.id, 'google');
});

test('origin: Mail von Microsoft', () => {
  const o = resolveOrigin({ source: 'outlook', from: 'account-security-noreply@accountprotection.microsoft.com' });
  assert.equal(o.service.id, 'microsoft');
  assert.ok(o.domains.includes('microsoftonline.com'));
});

test('origin: unbekannte Mail-Domain', () => {
  const o = resolveOrigin({ source: 'gmail', from: 'noreply@login.meinebank.de' });
  assert.deepEqual(o.domains, ['meinebank.de']);
});

test('origin: Freemailer gibt keine Domain', () => {
  const o = resolveOrigin({ source: 'gmail', from: 'irgendwer@gmail.com' });
  assert.deepEqual(o.domains, []);
});

test('ingest: Überweisung (Umlaut am Wortanfang) verhindert automatisches Absenden', () => {
  const item = ingest(new CodeStore(), { source: 'sms', from: 'Microsoft', text: 'Überweisung freigeben mit Code 482913' }, quiet);
  assert.equal(item.code, '482913');
  assert.equal(item.autoSubmit, false);
});
