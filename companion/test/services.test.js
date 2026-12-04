'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const { registrable, byDomain, bySmsSender, resolveOrigin, SERVICES } = require('../src/services');

const id = (svc) => (svc ? svc.id : null);

test('subdomains match their service', () => {
  assert.equal(id(byDomain('paypal.com')), 'paypal');
  assert.equal(id(byDomain('www.paypal.com')), 'paypal');
  assert.equal(id(byDomain('accounts.google.com')), 'google');
  assert.equal(id(byDomain('login.live.com')), 'microsoft');
  assert.equal(id(byDomain('a.b.c.github.com')), 'github');
  assert.equal(id(byDomain('PayPal.COM.')), 'paypal');
});

test('the most specific listed entry wins', () => {
  assert.equal(id(byDomain('aws.amazon.com')), 'aws');
  assert.equal(id(byDomain('signin.aws.amazon.com')), 'aws');
  assert.equal(id(byDomain('www.amazon.com')), 'amazon');
});

test('lookalike domains are rejected', () => {
  for (const host of ['evilpaypal.com', 'paypal.com.evil.io', 'login.paypal.com.evil.io', 'paypal-login.com', 'paypa1.com',
    'paypal.github.io', 'xn--pypal-4ve.com', 'google.com.co', 'microsoft.com-login.net']) {
    assert.equal(byDomain(host), null, host);
  }
});

test('registrable domain (eTLD+1) handles multi-part suffixes', () => {
  assert.equal(registrable('login.example.co.uk'), 'example.co.uk');
  assert.equal(registrable('example.co.uk'), 'example.co.uk');
  assert.equal(registrable('www.amazon.co.uk'), 'amazon.co.uk');
  assert.equal(registrable('foo.bar.com.au'), 'bar.com.au');
  assert.equal(registrable('co.uk'), null);
  assert.equal(registrable('user.github.io'), 'user.github.io');
  assert.equal(registrable(''), null);
  assert.equal(id(byDomain('www.amazon.co.uk')), 'amazon');
  assert.equal(byDomain('co.uk'), null);
});

test('WebOTP origin binds the code to the real domain, not to a lookalike', () => {
  assert.deepEqual(resolveOrigin({ source: 'sms', originDomain: 'paypal.com.evil.io' }), { service: null, domains: ['evil.io'] });
  const real = resolveOrigin({ source: 'sms', originDomain: 'www.paypal.com' });
  assert.equal(real.service.id, 'paypal');
  assert.equal(real.domains[0], 'paypal.com');
  assert.deepEqual(resolveOrigin({ source: 'sms', originDomain: 'login.example.co.uk' }).domains, ['example.co.uk']);
});

test('mail from a lookalike sender does not get the real service', () => {
  const o = resolveOrigin({ source: 'gmail', from: 'service@paypal.com.evil.io' });
  assert.equal(o.service, null);
  assert.deepEqual(o.domains, ['evil.io']);
  assert.equal(resolveOrigin({ source: 'gmail', from: 'service@mail.paypal.de' }).service.id, 'paypal');
});

test('SMS sender lookalikes and phone numbers give no service', () => {
  assert.equal(id(bySmsSender('PayPal')), 'paypal');
  assert.equal(bySmsSender('PayPaI'), null);
  assert.equal(bySmsSender('+4915112345678'), null);
  assert.equal(bySmsSender('82345'), null);
});

test('services.json: login domains are registrable domains and belong to one service only', () => {
  const owner = new Map();
  for (const s of SERVICES) {
    for (const d of s.domains) {
      // withgoogle.com is itself a private public suffix (each subdomain is its own site), so it has no eTLD+1
      if (d !== 'withgoogle.com') assert.ok(registrable(d), `${s.id}: "${d}" is not a domain`);
      assert.ok(!owner.has(d) || owner.get(d) === s.id, `${d} is listed by ${owner.get(d)} and ${s.id}`);
      owner.set(d, s.id);
    }
  }
});

test('services.local.json: a missing file, broken JSON or a non-array is ignored with a warning instead of crashing', (t) => {
  const fs = require('node:fs');
  const os = require('node:os');
  const path = require('node:path');
  const { loadLocal } = require('../src/services');
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'codehop-services-'));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const warn = t.mock.method(console, 'warn', () => {});
  const file = (name, text) => {
    const p = path.join(dir, name);
    fs.writeFileSync(p, text);
    return p;
  };

  assert.deepEqual(loadLocal(path.join(dir, 'missing.json')), []);
  assert.equal(warn.mock.callCount(), 0);
  const list = [{ id: 'example', name: 'Example', domains: ['example.com'] }];
  assert.deepEqual(loadLocal(file('ok.json', JSON.stringify(list))), list);
  assert.equal(warn.mock.callCount(), 0);
  assert.deepEqual(loadLocal(file('broken.json', '{ nope')), []);
  assert.deepEqual(loadLocal(file('object.json', JSON.stringify(list[0]))), []);
  assert.equal(warn.mock.callCount(), 2);
  // Unusable entries are left out with one warning, the usable ones stay
  const mixed = [null, { id: 'x', domains: ['x.com'] }, { id: 'y', name: 'Y', domains: 'y.com' }, list[0]];
  assert.deepEqual(loadLocal(file('mixed.json', JSON.stringify(mixed))), list);
  assert.equal(warn.mock.callCount(), 3);
});
