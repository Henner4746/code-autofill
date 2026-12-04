'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const pairing = require('../src/pairing');

const cases = JSON.parse(fs.readFileSync(path.join(__dirname, 'fixtures', 'pairing-hosts.json'), 'utf8'));
const TOKEN = 'abcdefghijklmnop0123';

test('fixture has allow and deny cases', () => {
  assert.ok(cases.allow.length >= 10);
  assert.ok(cases.deny.length >= 30);
});

test('every allow case passes the pairing allowlist', () => {
  for (const c of cases.allow) assert.equal(pairing.isPairingUrl(c.url), true, `${c.url} (${c.note})`);
});

test('every deny case fails the pairing allowlist', () => {
  for (const c of cases.deny) assert.equal(pairing.isPairingUrl(c.url), false, `${JSON.stringify(c.url)} (${c.note})`);
});

test('ipv4 parser is strict like the app', () => {
  assert.deepEqual(pairing.ipv4('192.168.0.1'), [192, 168, 0, 1]);
  assert.equal(pairing.ipv4('192.168.0.01'), null);
  assert.equal(pairing.ipv4('192.168.0.-1'), null);
  assert.equal(pairing.ipv4('1.2.3.4.5'), null);
  assert.equal(pairing.ipv4('1.2.3'), null);
  assert.equal(pairing.ipv4('256.1.1.1'), null);
});

test('isPairingHost takes bare hosts', () => {
  for (const h of ['localhost', '127.0.0.1', '10.0.0.1', '172.16.0.1', '192.168.1.2', '100.64.0.1', 'pc.tail1.ts.net', 'pc.local', 'PC.Local.']) {
    assert.equal(pairing.isPairingHost(h), true, h);
  }
  for (const h of ['', '.', '8.8.8.8', '169.254.1.1', '0.0.0.0', '192.168.1.2.', 'ts.net', 'local', '-pc.local', 'pc..local', '[::1]', 'evil.com']) {
    assert.equal(pairing.isPairingHost(h), false, h);
  }
  assert.equal(pairing.isPairingHost(undefined), false);
});

test('tokenOk follows the app: 16+ characters, no whitespace or control characters', () => {
  assert.equal(pairing.tokenOk(TOKEN), true);
  assert.equal(pairing.tokenOk('x'.repeat(16)), true);
  assert.equal(pairing.tokenOk('short-token-123'), false);
  assert.equal(pairing.tokenOk('abcdefgh ijklmnopq'), false);
  assert.equal(pairing.tokenOk('abcdefgh\u0007ijklmnopq'), false);
  assert.equal(pairing.tokenOk(''), false);
  assert.equal(pairing.tokenOk(undefined), false);
});

test('pairingLink builds a codeautofill:// link the app accepts', () => {
  const { url, link } = pairing.pairingLink({ host: '192.168.178.20', port: 47823, token: TOKEN });
  assert.equal(url, 'http://192.168.178.20:47823');
  assert.equal(link, `codeautofill://pair?url=${encodeURIComponent(url)}&token=${TOKEN}`);
  const q = new URL(link).searchParams;
  assert.equal(q.get('url'), url);
  assert.equal(q.get('token'), TOKEN);
  assert.equal(pairing.isPairingUrl(q.get('url')), true);
});

test('pairingLink encodes every shell-sensitive character of the token', () => {
  const token = "abc'def(ghi)jkl*mno!pq&r=s";
  const { link } = pairing.pairingLink({ host: '100.101.102.103', port: 47823, token });
  assert.doesNotMatch(link, /['()*!]/);
  assert.equal(new URL(link).searchParams.get('token'), token);
});

test('pairingLink refuses hosts, ports and tokens the app would reject', () => {
  const ok = { host: '192.168.1.2', port: 47823, token: TOKEN };
  for (const host of ['8.8.8.8', '0.0.0.0', '169.254.1.1', 'evil.com', '127.1', '192.168.1.2@evil.com', '[::1]', '']) {
    assert.throws(() => pairing.pairingLink({ ...ok, host }), /address/, host);
  }
  for (const port of [0, 65536, -1, 'x', undefined]) {
    assert.throws(() => pairing.pairingLink({ ...ok, port }), /address/, String(port));
  }
  for (const token of ['', 'short', 'has space in the token', undefined]) {
    assert.throws(() => pairing.pairingLink({ ...ok, token }), /token/, String(token));
  }
});

test('candidateAddresses keeps only LAN and Tailscale IPv4, home network first', () => {
  const nic = (address, extra = {}) => ({ address, family: 'IPv4', internal: false, ...extra });
  const interfaces = {
    'Loopback Pseudo-Interface 1': [nic('127.0.0.1', { internal: true }), { address: '::1', family: 'IPv6', internal: true }],
    Tailscale: [nic('100.101.102.103'), { address: 'fd7a:115c:a1e0::1', family: 'IPv6', internal: false }],
    Ethernet: [nic('10.0.0.7')],
    WLAN: [nic('192.168.178.20'), { address: 'fe80::1', family: 'IPv6', internal: false }],
    'Public uplink': [nic('203.0.113.5')],
    'APIPA adapter': [nic('169.254.12.34')],
    'vEthernet (WSL)': [nic('172.20.0.1')],
    'VMware Network Adapter VMnet8': [nic('192.168.56.1')],
    'Node 18 style': [nic('172.16.4.4', { family: 4 })],
    Empty: undefined,
  };
  assert.deepEqual(pairing.candidateAddresses(interfaces), [
    { name: 'WLAN', ip: '192.168.178.20' },
    { name: 'Tailscale', ip: '100.101.102.103' },
    { name: 'Ethernet', ip: '10.0.0.7' },
    { name: 'Node 18 style', ip: '172.16.4.4' },
  ]);
  for (const { ip } of pairing.candidateAddresses(interfaces)) {
    assert.equal(pairing.isPairingUrl(pairing.pairingLink({ host: ip, port: 47823, token: TOKEN }).url), true, ip);
  }
});

test('candidateAddresses copes with no network and with the real machine', () => {
  assert.deepEqual(pairing.candidateAddresses({}), []);
  assert.deepEqual(pairing.candidateAddresses(null), []);
  for (const { ip } of pairing.candidateAddresses()) assert.equal(pairing.isPairingHost(ip), true, ip);
});
