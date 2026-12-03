'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const { extractCode } = require('../src/extract');
const { resolveOrigin } = require('../src/services');

const CASES = [
  ['G-482913 ist dein Google-Bestätigungscode.', '482913'],
  ['Ihr Microsoft-Sicherheitscode lautet 8312', '8312'],
  ['Verwende den Code 274615, um dein Microsoft-Konto zu bestätigen.', '274615'],
  ['Your verification code is 739 204. Do not share it.', '739204'],
  ['123456 is your Instagram code. Don\'t share it.', '123456'],
  ['Dein WhatsApp-Code: 482-193\nTeile diesen Code nicht', '482193'],
  ['Your Amazon OTP is 556677. Valid for 10 minutes.\n\n@amazon.de #556677', '556677'],
  ['Sicherheitscode\n\nBitte verwenden Sie den folgenden Sicherheitscode für das Microsoft-Konto he*****@outlook.de.\n\nSicherheitscode: 4819263\n\nWenn Sie diesen Code nicht angefordert haben ...\n© 2026 Microsoft', '4819263'],
  ['Dein Anmeldecode für Discord lautet: 905321. Bestellnummer 4455667788', '905321'],
  ['Bestellung 302-1234567-1234567 wurde versandt. Betrag 49,99 €', null],
  ['Hallo, wir sehen uns um 18:30 am Bahnhof, Gleis 12.', null],
  ['Your Steam Guard code: 4FK9B', '4FK9B'],
  ['Ihre mTAN für die Überweisung von 250,00 EUR an DE89 3704 0044 0532 0130 00 lautet 718293', '718293'],
];

for (const [text, expected] of CASES) {
  test(`extract: ${text.slice(0, 50)}`, () => {
    const r = extractCode(text);
    assert.equal(r ? r.code : null, expected);
  });
}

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
  const { CodeStore } = require('../src/store');
  const { ingest } = require('../src/ingest');
  const store = new CodeStore();
  const item = ingest(store, { source: 'sms', from: 'Microsoft', text: 'Überweisung freigeben mit Code 482913' }, { info() {} });
  assert.equal(item.code, '482913');
  assert.equal(item.autoSubmit, false);
});
