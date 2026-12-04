'use strict';

// Origin binding as the extension gets it from codehop-core (wasm/, through lib/core.js): which page a code
// belongs to, when it is filled in and submitted on its own, and when it is masked. These were the tests of
// lib/origin.js; they now check the bindings and the extension's code objects against the core's rules.
// Runs without a browser: node --test (in the extension folder).

const test = require('node:test');
const assert = require('node:assert/strict');

const core = require('./core-node.js').loadCore();

const O = { ...core, registrableDomain: core.registrable };

const NOW = 1_800_000_000_000;
const MIN = 60_000;

/** A code as the service worker delivers it to content.js */
const code = (over = {}) => ({
  id: 'sms:1',
  code: '482913',
  source: 'sms',
  from: 'Contoso',
  serviceId: 'contoso',
  serviceName: 'Contoso',
  domains: ['contoso.com'],
  autoSubmit: true,
  receivedAt: NOW - MIN,
  expiresAt: NOW + 9 * MIN,
  used: false,
  ...over,
});
const at = { now: NOW };

// ------------------------------------------------------------------ registrableDomain

test('registrableDomain: plain, sub- and mail domains', () => {
  assert.equal(O.registrableDomain('login.contoso.com'), 'contoso.com');
  assert.equal(O.registrableDomain('contoso.com'), 'contoso.com');
  assert.equal(O.registrableDomain('LOGIN.Contoso.COM.'), 'contoso.com');
  assert.equal(O.registrableDomain('noreply@mail.contoso.com'), 'contoso.com');
});

test('registrableDomain: co.uk and other two-level suffixes', () => {
  assert.equal(O.registrableDomain('www.bbc.co.uk'), 'bbc.co.uk');
  assert.equal(O.registrableDomain('a.b.example.co.uk'), 'example.co.uk');
  assert.equal(O.registrableDomain('shop.example.com.au'), 'example.com.au');
  assert.equal(O.registrableDomain('user.github.io'), 'user.github.io');
});

test('registrableDomain: bare public suffixes have none', () => {
  for (const h of ['co.uk', 'com', 'github.io', 'com.au', '.co.uk.']) assert.equal(O.registrableDomain(h), null, h);
});

test('registrableDomain: localhost, IPv4 and IPv6 have none', () => {
  for (const h of ['localhost', '127.0.0.1', '192.168.178.1', '::1', '[::1]', 'fe80::1', '', null, undefined]) {
    assert.equal(O.registrableDomain(h), null, String(h));
  }
});

test('hostOf: URLs and bare hosts', () => {
  assert.equal(O.hostOf('https://Login.Contoso.com:8443/path?x=1'), 'login.contoso.com');
  assert.equal(O.hostOf('login.contoso.com'), 'login.contoso.com');
  assert.equal(O.hostOf('http://[::1]:3000/'), '[::1]');
  assert.equal(O.hostOf('not a url://'), '');
  assert.equal(O.hostOf(''), '');
});

// ------------------------------------------------------------------ matchesHere / foreignHere

test('subdomains of the code domain are allowed', () => {
  for (const page of ['https://contoso.com/', 'https://login.contoso.com/x', 'https://a.b.login.contoso.com', 'login.contoso.com']) {
    assert.equal(O.matchesHere(code(), page), true, page);
  }
});

test('a code listed for a subdomain matches that subdomain and below only', () => {
  const c = code({ domains: ['signin.aws.amazon.com'] });
  assert.equal(O.matchesHere(c, 'https://signin.aws.amazon.com/'), true);
  assert.equal(O.matchesHere(c, 'https://eu.signin.aws.amazon.com/'), true);
  assert.equal(O.matchesHere(c, 'https://www.amazon.com/'), false);
});

test('lookalike hosts are rejected: paypa1.com', () => {
  const c = code({ serviceId: 'paypal', domains: ['paypal.com'] });
  assert.equal(O.matchesHere(c, 'https://www.paypa1.com/signin'), false);
  assert.equal(O.foreignHere(c, 'https://www.paypa1.com/signin'), true);
});

test('lookalike hosts are rejected: paypal.com.evil.io', () => {
  const c = code({ serviceId: 'paypal', domains: ['paypal.com'] });
  assert.equal(O.matchesHere(c, 'https://paypal.com.evil.io/'), false);
  assert.equal(O.matchesHere(c, 'https://www.paypal.com.evil.io/login'), false);
  assert.equal(O.foreignHere(c, 'https://paypal.com.evil.io/'), true);
});

test('lookalike hosts are rejected: suffix glued to the name, punycode', () => {
  const c = code();
  assert.equal(O.matchesHere(c, 'https://evilcontoso.com/'), false);
  assert.equal(O.matchesHere(c, 'https://contoso.com-login.io/'), false);
  assert.equal(O.matchesHere(c, 'https://xn--cntoso-9ya.com/'), false);
});

test('co.uk: the registrable domain counts, a neighbour under co.uk does not', () => {
  const c = code({ domains: ['example.co.uk'] });
  assert.equal(O.matchesHere(c, 'https://login.example.co.uk/'), true);
  assert.equal(O.matchesHere(c, 'https://evil.co.uk/'), false);
  assert.equal(O.matchesHere(c, 'https://example.co.uk.evil.io/'), false);
});

test('a bare public suffix in the domain list never matches a whole zone', () => {
  assert.equal(O.matchesHere(code({ domains: ['co.uk'] }), 'https://evil.co.uk/'), false);
  assert.equal(O.matchesHere(code({ domains: ['github.io'] }), 'https://attacker.github.io/'), false);
  assert.equal(O.matchesHere(code({ domains: ['com'] }), 'https://anything.com/'), false);
  assert.equal(O.matchesHere(code({ domains: [''] }), 'https://anything.com/'), false);
});

test('localhost and IP pages never match and never auto-submit', () => {
  for (const page of ['http://localhost:3000/', 'http://127.0.0.1/', 'http://[::1]/', '192.168.0.10']) {
    for (const domains of [['contoso.com'], ['localhost'], ['127.0.0.1']]) {
      const c = code({ domains });
      assert.equal(O.matchesHere(c, page), false, `${page} ${domains}`);
      assert.equal(O.shouldAutoFill(c, page, at), false, `${page} ${domains}`);
    }
  }
});

test('a code without domains is not foreign but never matches (unknown origin: suggestion only)', () => {
  const c = code({ domains: [] });
  assert.equal(O.foreignHere(c, 'https://contoso.com/'), false);
  assert.equal(O.matchesHere(c, 'https://contoso.com/'), false);
  assert.equal(O.shouldAutoFill(c, 'https://contoso.com/', at), false);
  assert.equal(O.displayCode(c, 'https://contoso.com/'), '482913');
});

// ------------------------------------------------------------------ masking

test('a foreign code is masked, a matching one is shown in full', () => {
  assert.equal(O.displayCode(code(), 'https://login.evil.io/'), '••••13');
  assert.equal(O.displayCode(code(), 'https://login.contoso.com/'), '482913');
  assert.equal(O.displayCode(code(), 'http://localhost/'), '••••13');
  assert.equal(O.maskCode('12'), '12');
  assert.equal(O.maskCode('A1B2C3D4'), '••••••D4');
});

// ------------------------------------------------------------------ shouldAutoFill / shouldAutoSubmit

test('a fresh, trusted code on its own site is filled in and submitted', () => {
  assert.equal(O.shouldAutoFill(code(), 'https://login.contoso.com/', at), true);
  assert.equal(O.shouldAutoSubmit(code(), 'https://login.contoso.com/', { ...at, autoSubmit: true }), true);
  assert.equal(O.shouldAutoSubmit(code(), 'login.contoso.com', at), true); // setting defaults to on
});

test('the "submit automatically" setting off: filled in, not submitted', () => {
  assert.equal(O.shouldAutoFill(code(), 'https://login.contoso.com/', at), true);
  assert.equal(O.shouldAutoSubmit(code(), 'https://login.contoso.com/', { ...at, autoSubmit: false }), false);
});

test('a code on a foreign site is never filled in or submitted', () => {
  assert.equal(O.shouldAutoFill(code(), 'https://login.evil.io/', at), false);
  assert.equal(O.shouldAutoSubmit(code(), 'https://paypal.com.evil.io/', at), false);
});

test('finance codes are never auto-submitted, even with autoSubmit set', () => {
  for (const serviceId of ['paypal', 'sparkasse', 'n26', 'revolut', 'coinbase', 'PayPal']) {
    const c = code({ serviceId, domains: ['bank.example'] });
    assert.equal(O.shouldAutoSubmit(c, 'https://login.bank.example/', at), false, serviceId);
    assert.equal(O.shouldAutoFill(c, 'https://login.bank.example/', at), false, serviceId);
  }
});

test('TAN / payment codes are never auto-submitted', () => {
  for (const preview of ['Ihre mTAN für die Überweisung lautet 482913', 'pushTAN: 482913', 'Payment approval code 482913', 'Zahlungsfreigabe 482913']) {
    assert.equal(O.shouldAutoSubmit(code({ preview }), 'https://login.contoso.com/', at), false, preview);
  }
  // The pipeline or the companion already set autoSubmit=false for these; that alone blocks too
  assert.equal(O.shouldAutoSubmit(code({ autoSubmit: false }), 'https://login.contoso.com/', at), false);
  assert.equal(O.shouldAutoSubmit(code({ preview: 'Your Contoso security code' }), 'https://login.contoso.com/', at), true);
});

test('spam codes are never auto-submitted', () => {
  assert.equal(O.shouldAutoSubmit(code({ spam: true }), 'https://login.contoso.com/', at), false);
  assert.equal(O.shouldAutoFill(code({ spam: true }), 'https://login.contoso.com/', at), false);
});

test('unverified codes are never auto-submitted (companion codes without the flag still count)', () => {
  assert.equal(O.shouldAutoSubmit(code({ verified: false }), 'https://login.contoso.com/', at), false);
  assert.equal(O.shouldAutoSubmit(code({ verified: true }), 'https://login.contoso.com/', at), true);
  assert.equal(O.shouldAutoSubmit(code({ verified: undefined }), 'https://login.contoso.com/', at), true);
});

test('autoSubmit must be exactly true (missing or truthy strings do not count)', () => {
  assert.equal(O.shouldAutoFill(code({ autoSubmit: undefined }), 'https://contoso.com/', at), false);
  assert.equal(O.shouldAutoFill(code({ autoSubmit: 'yes' }), 'https://contoso.com/', at), false);
  assert.equal(O.shouldAutoFill(null, 'https://contoso.com/', at), false);
});

test('stale, expired or used codes are not filled in on their own', () => {
  assert.equal(O.shouldAutoFill(code({ receivedAt: NOW - 5 * MIN }), 'https://contoso.com/', at), false);
  assert.equal(O.shouldAutoFill(code({ receivedAt: NOW - 5 * MIN + 1 }), 'https://contoso.com/', at), true);
  assert.equal(O.shouldAutoFill(code({ expiresAt: NOW }), 'https://contoso.com/', at), false);
  assert.equal(O.shouldAutoFill(code({ used: true }), 'https://contoso.com/', at), false);
  assert.equal(O.shouldAutoFill(code({ receivedAt: undefined }), 'https://contoso.com/', at), false);
});

test('the auto-fill decision depends on the top page passed in, not on the frame', () => {
  // content.js passes the top-level host; a Contoso login framed on a foreign page must not count
  assert.equal(O.shouldAutoFill(code(), 'https://evil.io/embed', at), false);
  assert.equal(O.shouldAutoFill(code(), '', at), false);
});

// ------------------------------------------------------------------ finance flag from the companion (1.2)

test('finance: true from the companion blocks auto-fill and auto-submit, even with autoSubmit set', () => {
  // The companion always sends autoSubmit=false with finance=true; the flag alone must block as well
  const c = code({ finance: true, serviceId: 'contoso', domains: ['contoso.com'] });
  assert.equal(O.shouldAutoFill(c, 'https://login.contoso.com/', at), false);
  assert.equal(O.shouldAutoSubmit(c, 'https://login.contoso.com/', { ...at, autoSubmit: true }), false);
  assert.equal(O.shouldAutoSubmit({ ...c, autoSubmit: false }, 'https://login.contoso.com/', at), false);
  assert.equal(O.isFinance(c), true);
});

test('finance: false or missing does not block a trusted code on its own site', () => {
  assert.equal(O.shouldAutoSubmit(code({ finance: false }), 'https://login.contoso.com/', at), true);
  assert.equal(O.isFinance(code({ finance: false })), false);
  assert.equal(O.isFinance(code()), false);
  // Only exactly true counts as the companion's flag
  assert.equal(O.isFinance(code({ finance: 'false' })), false);
});

test('isFinance: finance flag, finance service list, and the preview check for the extension\'s own codes', () => {
  assert.equal(O.isFinance(code({ finance: true })), true);
  assert.equal(O.isFinance(code({ serviceId: 'paypal' })), true);
  assert.equal(O.isFinance(code({ preview: 'pushTAN: 482913' })), true);
  assert.equal(O.isFinance(code({ preview: 'Your Contoso security code' })), false);
  assert.equal(O.isFinance(null), false);
});

test('companion codes without preview: finance flag decides, no text needed', () => {
  // Since 1.2 companion codes carry no message text at all
  const fromCompanion = code({ id: '6f1c2a7e-3b0d-4d5e-9a51-2c8f7b4e1d90', finance: true, autoSubmit: false });
  assert.equal('preview' in fromCompanion, false);
  assert.equal(O.shouldAutoFill(fromCompanion, 'https://contoso.com/', at), false);
});

// ------------------------------------------------------------------ per-site "don't auto-submit"

test('siteOf: registrable domain of the page, none for localhost and IP addresses', () => {
  assert.equal(O.siteOf('https://login.contoso.com/x'), 'contoso.com');
  assert.equal(O.siteOf('https://www.bbc.co.uk/'), 'bbc.co.uk');
  assert.equal(O.siteOf('login.contoso.com'), 'contoso.com');
  assert.equal(O.siteOf('http://localhost:3000/'), null);
  assert.equal(O.siteOf('http://127.0.0.1/'), null);
  assert.equal(O.siteOf(''), null);
});

test('a site on the "don\'t auto-submit" list: still filled in, never submitted', () => {
  const s = { ...at, autoSubmit: true, noAutoSubmitSites: ['contoso.com'] };
  assert.equal(O.shouldAutoFill(code(), 'https://login.contoso.com/', s), true);
  assert.equal(O.shouldAutoSubmit(code(), 'https://login.contoso.com/', s), false);
  assert.equal(O.shouldAutoSubmit(code(), 'https://contoso.com/', s), false);
});

test('the "don\'t auto-submit" list only covers the listed sites', () => {
  const c = code({ domains: ['contoso.com', 'contoso-login.net'] });
  const s = { ...at, noAutoSubmitSites: ['fabrikam.com'] };
  assert.equal(O.shouldAutoSubmit(c, 'https://login.contoso.com/', s), true);
  // Another site of the same service is not covered by the entry for contoso.com
  assert.equal(O.shouldAutoSubmit(c, 'https://contoso-login.net/', { ...at, noAutoSubmitSites: ['contoso.com'] }), true);
  // Lookalikes and suffix tricks do not match a listed site either way
  assert.equal(O.siteListed('https://contoso.com.evil.io/', ['contoso.com']), false);
  assert.equal(O.siteListed('https://evilcontoso.com/', ['contoso.com']), false);
});

test('the "don\'t auto-submit" list tolerates bad input', () => {
  for (const sites of [undefined, null, 'contoso.com', [], [null, '', 42]]) {
    assert.equal(O.shouldAutoSubmit(code(), 'https://login.contoso.com/', { ...at, noAutoSubmitSites: sites }), true, String(sites));
  }
  assert.equal(O.siteListed('https://LOGIN.Contoso.com/', ['Contoso.COM']), true);
  assert.equal(O.siteListed('http://localhost/', ['localhost']), false);
});

test('the autoSubmit setting off still wins over an empty site list', () => {
  assert.equal(O.shouldAutoSubmit(code(), 'https://contoso.com/', { ...at, autoSubmit: false, noAutoSubmitSites: [] }), false);
});

// ------------------------------------------------------------------ grouped digits for the popup

test('groupCode: groups of three, eight digits as four and four, short codes whole', () => {
  assert.deepEqual(O.groupCode('482913'), ['482', '913']);
  assert.deepEqual(O.groupCode('12345678'), ['1234', '5678']);
  assert.deepEqual(O.groupCode('1234567'), ['123', '456', '7']);
  assert.deepEqual(O.groupCode('12345'), ['123', '45']);
  assert.deepEqual(O.groupCode('1234'), ['1234']);
  assert.deepEqual(O.groupCode('A1B2C3D4E'), ['A1B', '2C3', 'D4E']);
  assert.deepEqual(O.groupCode(''), []);
  assert.equal(O.groupCode('482913').join(''), '482913');
});
