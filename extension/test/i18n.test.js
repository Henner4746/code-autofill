'use strict';

// Translation checks: _locales/en and _locales/de carry the same keys and placeholders, every key the code
// uses exists, no key is unused, and no German UI text is left outside _locales.

const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const { LOCALES, readMessages, stubI18n } = require('./i18n-stub.js');

const EXT = path.join(__dirname, '..');
const LANGS = ['en', 'de'];
const messages = Object.fromEntries(LANGS.map((l) => [l, readMessages(l)]));
const manifest = JSON.parse(fs.readFileSync(path.join(EXT, 'manifest.json'), 'utf8'));

/** Extension source files shipped to the browser (no tests, no tooling) */
function sources() {
  const top = fs.readdirSync(EXT).filter((f) => /\.(js|html)$/.test(f));
  const lib = fs.readdirSync(path.join(EXT, 'lib')).filter((f) => f.endsWith('.js')).map((f) => `lib/${f}`);
  return [...top, ...lib].map((f) => ({ file: f, text: fs.readFileSync(path.join(EXT, f), 'utf8') }));
}

/** Keys referenced by the code: t('key'), data-i18n*="key" and __MSG_key__ in the manifest */
function usedKeys() {
  const used = new Map();
  const add = (key, where) => used.set(key, where);
  for (const { file, text } of sources()) {
    for (const m of text.matchAll(/\bt\(\s*'([^']+)'/g)) add(m[1], file);
    for (const m of text.matchAll(/data-i18n(?:-[a-z-]+)?="([^"]+)"/g)) add(m[1], file);
  }
  for (const m of JSON.stringify(manifest).matchAll(/__MSG_(\w+)__/g)) add(m[1], 'manifest.json');
  return used;
}

const placeholderNames = (entry) => [...entry.message.matchAll(/\$([a-zA-Z0-9_@]+)\$/g)].map((m) => m[1].toLowerCase()).sort();

test('manifest: default_locale "en" exists and the description is translated', () => {
  assert.equal(manifest.default_locale, 'en');
  assert.equal(manifest.description, '__MSG_appDescription__');
  assert.deepEqual(fs.readdirSync(LOCALES).sort(), [...LANGS].sort());
});

test('en and de have identical keys', () => {
  assert.deepEqual(Object.keys(messages.de).sort(), Object.keys(messages.en).sort());
});

test('en and de have identical placeholders, and every placeholder is defined and used', () => {
  for (const key of Object.keys(messages.en)) {
    const en = messages.en[key];
    const de = messages.de[key];
    assert.deepEqual(de.placeholders || {}, en.placeholders || {}, `${key}: placeholders differ`);
    for (const lang of LANGS) {
      const entry = messages[lang][key];
      const defined = Object.keys(entry.placeholders || {}).map((n) => n.toLowerCase()).sort();
      assert.deepEqual([...new Set(placeholderNames(entry))].sort(), defined, `${lang}/${key}: $placeholder$ in the text vs. defined`);
    }
  }
});

test('messages are well formed: valid key names, non-empty text, no pictographic symbols', () => {
  for (const lang of LANGS) {
    for (const [key, entry] of Object.entries(messages[lang])) {
      assert.match(key, /^[A-Za-z0-9_]+$/, `${lang}: bad key ${key}`);
      assert.equal(typeof entry.message, 'string', `${lang}/${key}`);
      assert.ok(entry.message.trim(), `${lang}/${key} is empty`);
      assert.ok(!/\p{Extended_Pictographic}/u.test(entry.message), `${lang}/${key} contains a pictographic symbol`);
    }
  }
});

test('every key used in the code exists', () => {
  const used = usedKeys();
  assert.ok(used.size > 40, `found only ${used.size} keys, the scan is broken`);
  for (const [key, file] of used) assert.ok(key in messages.en, `${file} uses missing key "${key}"`);
});

test('no key is unused', () => {
  const used = usedKeys();
  const unused = Object.keys(messages.en).filter((k) => !used.has(k));
  assert.deepEqual(unused, []);
});

test('no German UI text is left outside _locales', () => {
  for (const { file, text } of sources()) {
    // Same words as the release check; the [x] classes keep this file itself out of that check
    assert.ok(!/Acht[u]ng|Kopi[e]ren|Ausbl[e]nden|vor [0-9]* ?Min|Zweim[a]l/.test(text), `${file} still contains German UI text`);
  }
});

test('lib/i18n.js: getMessage with substitutions, key as fallback, ago() in both languages', () => {
  for (const [lang, expect] of [['en', ['3 min ago', 'just now', 'Code from Contoso filled in']], ['de', ['3 Min.', 'gerade eben', 'Code von Contoso eingefügt']]]) {
    const ctx = { chrome: { i18n: stubI18n(lang) }, Date };
    ctx.self = ctx;
    vm.createContext(ctx);
    vm.runInContext(fs.readFileSync(path.join(EXT, 'lib', 'i18n.js'), 'utf8'), ctx);
    const { t, ago } = ctx.CAI18n;
    const now = 1_000_000_000;
    assert.ok(ago(now - 3 * 60_000, now).endsWith(expect[0]), ago(now - 3 * 60_000, now));
    assert.equal(ago(now - 3 * 60_000, now), stubI18n(lang).getMessage('timeMinutesAgo', ['3']));
    assert.equal(ago(now - 10_000, now), expect[1]);
    assert.equal(t('toastFilled', 'Contoso'), expect[2]);
    assert.equal(t('noSuchKey'), 'noSuchKey');
  }
});
