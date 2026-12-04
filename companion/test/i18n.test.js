'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const i18n = require('../src/i18n');

const placeholders = (s) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();

test('en and de have the same keys', () => {
  const en = Object.keys(i18n.STRINGS.en).sort();
  const de = Object.keys(i18n.STRINGS.de).sort();
  assert.deepEqual(de, en);
  assert.ok(en.length > 20);
});

test('every key has the same placeholders in en and de', () => {
  for (const key of Object.keys(i18n.STRINGS.en)) {
    assert.deepEqual(placeholders(i18n.STRINGS.de[key]), placeholders(i18n.STRINGS.en[key]), key);
  }
});

test('no string is empty', () => {
  for (const lang of i18n.SUPPORTED) {
    for (const [key, s] of Object.entries(i18n.STRINGS[lang])) assert.ok(typeof s === 'string' && s.length > 0, `${lang}:${key}`);
  }
});

test('language detection: CODEHOP_LANG wins, then the system locale, default English', () => {
  assert.equal(i18n.detectLang({ env: {}, locale: 'de-DE' }), 'de');
  assert.equal(i18n.detectLang({ env: {}, locale: 'de-AT' }), 'de');
  assert.equal(i18n.detectLang({ env: {}, locale: 'en-US' }), 'en');
  assert.equal(i18n.detectLang({ env: {}, locale: 'fr-FR' }), 'en');
  assert.equal(i18n.detectLang({ env: {}, locale: '' }), 'en');
  assert.equal(i18n.detectLang({ env: { CODEHOP_LANG: 'en' }, locale: 'de-DE' }), 'en');
  assert.equal(i18n.detectLang({ env: { CODEHOP_LANG: 'DE' }, locale: 'en-US' }), 'de');
  assert.equal(i18n.detectLang({ env: { CODEHOP_LANG: 'de_CH.UTF-8' }, locale: 'en-US' }), 'de');
  // An unsupported override falls through to the system locale
  assert.equal(i18n.detectLang({ env: { CODEHOP_LANG: 'xx' }, locale: 'de-DE' }), 'de');
});

test('t() fills placeholders and follows the selected language', (t) => {
  const before = i18n.getLang();
  t.after(() => i18n.setLang(before));

  i18n.setLang('en');
  assert.equal(i18n.t('server.wsConnected', { client: 'phone' }), '[ws] phone connected');
  i18n.setLang('de');
  assert.equal(i18n.t('server.wsConnected', { client: 'phone' }), '[ws] phone verbunden');
  // A missing parameter stays visible instead of printing "undefined"
  assert.equal(i18n.t('server.wsConnected'), '[ws] {client} verbunden');
  // Unknown language -> English
  assert.equal(i18n.setLang('fr'), 'en');
  assert.equal(i18n.t('no.such.key'), 'no.such.key');
});
