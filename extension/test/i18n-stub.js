'use strict';

// chrome.i18n stand-in for the vm-based tests: reads _locales/<locale>/messages.json and resolves named
// placeholders and $1..$9 substitutions the way chrome.i18n.getMessage does. Not a test file itself.

const fs = require('node:fs');
const path = require('node:path');

const LOCALES = path.join(__dirname, '..', '_locales');

function readMessages(locale) {
  return JSON.parse(fs.readFileSync(path.join(LOCALES, locale, 'messages.json'), 'utf8'));
}

/** Resolve one message like Chrome: named $placeholders$ first, then $1..$9 inside them, $$ is a dollar */
function resolve(entry, subs = []) {
  const list = [].concat(subs);
  const named = {};
  for (const [name, p] of Object.entries(entry.placeholders || {})) named[name.toLowerCase()] = p.content;
  const sub = (text) => text.replace(/\$(\$|[1-9])/g, (m, d) => (d === '$' ? '$' : list[Number(d) - 1] ?? ''));
  return entry.message
    .replace(/\$([a-zA-Z0-9_@]+)\$/g, (m, name) => (name.toLowerCase() in named ? sub(named[name.toLowerCase()]) : m))
    .replace(/\$\$/g, '$');
}

function stubI18n(locale = 'en') {
  const messages = readMessages(locale);
  return {
    getMessage: (key, subs) => (messages[key] ? resolve(messages[key], subs) : ''),
    getUILanguage: () => locale,
  };
}

module.exports = { LOCALES, readMessages, resolve, stubI18n };

// Run by `node --test` (this file sits in test/): check the stub itself against Chrome's documented rules.
if (require.main === module) {
  const test = require('node:test');
  const assert = require('node:assert/strict');
  test('i18n stub resolves named placeholders, $1..$9 and $$ like chrome.i18n', () => {
    const entry = { message: 'A $WHO$ paid $$5 to $site$', placeholders: { who: { content: '$1' }, site: { content: '$2' } } };
    assert.equal(resolve(entry, ['Ann', 'x.test']), 'A Ann paid $5 to x.test');
    assert.equal(stubI18n('en').getMessage('no-such-key'), '');
    assert.equal(stubI18n('de').getMessage('stateSignedInAs', ['a@b.de']), 'Angemeldet als a@b.de');
  });
}
