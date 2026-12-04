'use strict';

// Unit tests for `npm run doctor`. Every system probe (DPAPI, ports, scheduled tasks, firewall, network) is a
// fake here, so nothing on this machine is read or touched and no network is used.

const test = require('node:test');
const assert = require('node:assert/strict');
const i18n = require('../src/i18n');
const doctor = require('../src/doctor');

const TOKENS = { extension: 'ext-secret-token-0123456789', phone: 'phone-secret-token-0123456789' };
const APP_PASSWORD = 'abcd efgh ijkl mnop';
const CLIENT_ID = '0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0';

function english(t) {
  const before = i18n.getLang();
  i18n.setLang('en');
  t.after(() => i18n.setLang(before));
}

const NETSTAT_EN = `
Active Connections

  Proto  Local Address          Foreign Address        State
  TCP    0.0.0.0:135            0.0.0.0:0              LISTENING
  TCP    0.0.0.0:47823          0.0.0.0:0              LISTENING
  TCP    127.0.0.1:47823        127.0.0.1:53211        ESTABLISHED
  TCP    192.168.1.20:47823     192.168.1.50:41234     ESTABLISHED
  TCP    [::]:47823             [::]:0                 LISTENING
  UDP    0.0.0.0:47823          *:*
`;
const NETSTAT_DE = `
Aktive Verbindungen

  Proto  Lokale Adresse         Remoteadresse          Status
  TCP    127.0.0.1:47823        0.0.0.0:0              ABHÖREN
  TCP    127.0.0.1:478230       0.0.0.0:0              ABHÖREN
`;

/** Fake probes for a healthy Windows setup with Gmail and Outlook; override per test. */
function probes(over = {}) {
  const cfg = {
    port: 47823,
    host: '0.0.0.0',
    tokens: TOKENS,
    gmail: { enabled: true, user: 'someone@gmail.com' },
    outlook: { enabled: true, clientId: CLIENT_ID },
  };
  const files = {
    'secrets.bin': JSON.stringify({ gmailAppPassword: APP_PASSWORD }),
    'msal-cache.bin': JSON.stringify({ Account: { a: { username: 'someone@outlook.com' } }, RefreshToken: { r: { secret: 'refresh-secret-xyz' } } }),
  };
  const calls = { firewallRule: 0, imap: 0, tls: 0 };
  const p = {
    calls,
    platform: 'win32',
    nodeVersion: '24.14.0',
    readConfig: () => JSON.stringify(cfg),
    decryptFile: async (f) => (f in files ? files[f] : null),
    health: async () => true,
    netstat: async () => NETSTAT_EN,
    taskExists: async (name) => name === 'Codehop',
    firewallRule: async (name) => (calls.firewallRule++, name === 'Codehop companion' ? { count: 1, enabled: 1 } : { count: 0, enabled: 0 }),
    imapReachable: async () => (calls.imap++, true),
    tlsReachable: async () => (calls.tls++, true),
    ...over,
  };
  return p;
}

const statuses = (results) => results.map((r) => r.status);

test('formatResult: plain status words, hint indented below anything that is not OK', (t) => {
  english(t);
  assert.equal(doctor.formatResult({ status: 'ok', text: 'Node.js 24.0.0', hint: 'ignored' }), 'OK    Node.js 24.0.0');
  assert.equal(doctor.formatResult({ status: 'warn', text: 'No task', hint: 'Run it' }), 'WARN  No task\n      Fix: Run it');
  assert.equal(doctor.formatResult({ status: 'fail', text: 'Down' }), 'FAIL  Down');
  assert.deepEqual(Object.values(doctor.STATUS), ['OK', 'WARN', 'FAIL']);
});

test('formatResult follows the language', (t) => {
  const before = i18n.getLang();
  t.after(() => i18n.setLang(before));
  i18n.setLang('de');
  assert.equal(doctor.formatResult({ status: 'fail', text: 'x', hint: 'y' }), 'FAIL  x\n      Lösung: y');
});

test('summarize: exit code 1 only when a check failed', () => {
  assert.deepEqual(doctor.summarize([{ status: 'ok' }, { status: 'warn' }]), { ok: 1, warn: 1, fail: 0, exitCode: 0 });
  assert.deepEqual(doctor.summarize([{ status: 'ok' }, { status: 'fail' }, { status: 'fail' }]), { ok: 1, warn: 0, fail: 2, exitCode: 1 });
  assert.equal(doctor.summarize([]).exitCode, 0);
});

test('formatReport: title, one line per check, summary; no emoji or check marks', (t) => {
  english(t);
  const report = doctor.formatReport([
    { status: 'ok', text: 'a' },
    { status: 'warn', text: 'b', hint: 'c' },
    { status: 'fail', text: 'd', hint: 'e' },
  ]);
  assert.equal(report, ['Codehop doctor - read-only self-check (changes nothing)', '', 'OK    a', 'WARN  b', '      Fix: c', 'FAIL  d', '      Fix: e', '', '1 OK, 1 WARN, 1 FAIL'].join('\n'));
  assert.match(report, /^[\x20-\x7e\n]+$/);
});

test('checkNode: 22 or newer', (t) => {
  english(t);
  assert.equal(doctor.checkNode('22.0.0').status, 'ok');
  assert.equal(doctor.checkNode('24.14.0').status, 'ok');
  const old = doctor.checkNode('20.18.1');
  assert.equal(old.status, 'fail');
  assert.match(old.text, /20\.18\.1.*22/);
  assert.match(old.hint, /nodejs\.org/);
});

test('checkConfig: missing, broken, bad port, valid with defaults merged', (t) => {
  english(t);
  assert.equal(doctor.checkConfig(null, 'C:/x/config.json').result.status, 'fail');
  assert.match(doctor.checkConfig(null, 'C:/x/config.json').result.hint, /npm run setup/);
  assert.equal(doctor.checkConfig('{not json', 'C:/x/config.json').result.status, 'fail');
  assert.equal(doctor.checkConfig('[]', 'C:/x/config.json').cfg, null);
  assert.equal(doctor.checkConfig('{"port":"80a"}', 'C:/x/config.json').result.status, 'fail');
  assert.equal(doctor.checkConfig('{"port":70000}', 'C:/x/config.json').result.status, 'fail');
  const { cfg, result } = doctor.checkConfig('{"host":"127.0.0.1"}', 'C:/x/config.json');
  assert.equal(result.status, 'ok');
  assert.equal(cfg.port, 47823);
  assert.equal(cfg.host, '127.0.0.1');
  assert.equal(cfg.gmail.enabled, false);
});

test('checkTokens: says "present", never prints a token', (t) => {
  english(t);
  const results = doctor.checkTokens({ tokens: TOKENS });
  assert.deepEqual(statuses(results), ['ok', 'ok']);
  assert.ok(!JSON.stringify(results).includes(TOKENS.extension));
  assert.ok(!JSON.stringify(results).includes(TOKENS.phone));
  assert.deepEqual(statuses(doctor.checkTokens({ tokens: { extension: '', phone: '' } })), ['fail', 'warn']);
});

test('listeningAddresses: reads listening sockets from English and German netstat output', () => {
  assert.deepEqual(doctor.listeningAddresses(NETSTAT_EN, 47823).sort(), ['0.0.0.0', '::']);
  assert.deepEqual(doctor.listeningAddresses(NETSTAT_DE, 47823), ['127.0.0.1']);
  assert.deepEqual(doctor.listeningAddresses(NETSTAT_EN, 47824), []);
  assert.deepEqual(doctor.listeningAddresses('', 47823), []);
});

test('bindMatches and probeHost', () => {
  assert.equal(doctor.bindMatches(['0.0.0.0'], '0.0.0.0'), true);
  assert.equal(doctor.bindMatches(['::'], '0.0.0.0'), true);
  assert.equal(doctor.bindMatches(['127.0.0.1'], '0.0.0.0'), false);
  assert.equal(doctor.bindMatches(['127.0.0.1'], '127.0.0.1'), true);
  assert.equal(doctor.bindMatches(['0.0.0.0'], '127.0.0.1'), false);
  assert.equal(doctor.bindMatches(['::1'], 'localhost'), true);
  assert.equal(doctor.probeHost('0.0.0.0'), '127.0.0.1');
  assert.equal(doctor.probeHost('::'), '127.0.0.1');
  assert.equal(doctor.probeHost('192.168.1.20'), '192.168.1.20');
});

test('runChecks: a healthy setup is all OK and prints no secret', async (t) => {
  english(t);
  const p = probes();
  const results = await doctor.runChecks(p);
  assert.deepEqual(statuses(results), Array(results.length).fill('ok'), doctor.formatReport(results));
  assert.equal(results.length, 11);
  const report = doctor.formatReport(results);
  for (const secret of [TOKENS.extension, TOKENS.phone, APP_PASSWORD, 'refresh-secret-xyz', CLIENT_ID]) assert.ok(!report.includes(secret), secret);
  assert.match(report, /Extension token present/);
  assert.match(report, /0\.0\.0\.0:47823/);
  assert.equal(doctor.summarize(results).exitCode, 0);
  assert.equal(p.calls.imap, 1);
  assert.equal(p.calls.tls, 1);
});

test('runChecks: companion not running is FAIL with a hint, exit code 1', async (t) => {
  english(t);
  const results = await doctor.runChecks(probes({ health: async () => false, netstat: async () => '' }));
  const port = results.find((r) => /not running on port 47823/.test(r.text));
  assert.equal(port.status, 'fail');
  assert.match(port.hint, /npm start/);
  assert.equal(doctor.summarize(results).exitCode, 1);
});

test('runChecks: port taken by another program, or bound differently than configured', async (t) => {
  english(t);
  const foreign = await doctor.runChecks(probes({ health: async () => false }));
  assert.ok(foreign.some((r) => r.status === 'fail' && /used by another program/.test(r.text)));
  const mismatch = await doctor.runChecks(probes({ netstat: async () => NETSTAT_DE }));
  assert.ok(mismatch.some((r) => r.status === 'warn' && /listens on 127\.0\.0\.1, but the configuration says 0\.0\.0\.0/.test(r.text)));
});

test('runChecks: legacy task and legacy firewall rule are warnings', async (t) => {
  english(t);
  const results = await doctor.runChecks(
    probes({
      taskExists: async (name) => name === 'Code Autofill',
      firewallRule: async (name) => (name === 'Code Autofill' ? { count: 1, enabled: 1 } : { count: 0, enabled: 0 }),
    })
  );
  const text = doctor.formatReport(results);
  assert.match(text, /WARN {2}No autostart task "Codehop"/);
  assert.match(text, /WARN {2}Old autostart task "Code Autofill" is still registered/);
  assert.match(text, /WARN {2}Firewall rule still has the old name "Code Autofill"/);
  assert.equal(doctor.summarize(results).exitCode, 0);
});

test('runChecks: missing firewall rule shows the command to add it; loopback needs no rule', async (t) => {
  english(t);
  const missing = await doctor.runChecks(probes({ firewallRule: async () => ({ count: 0, enabled: 0 }) }));
  const fw = missing.find((r) => /No firewall rule/.test(r.text));
  assert.equal(fw.status, 'warn');
  assert.match(fw.hint, /New-NetFirewallRule -DisplayName "Codehop companion" .* -LocalPort 47823 -Profile Private/);

  const p = probes({ readConfig: () => JSON.stringify({ host: '127.0.0.1', tokens: TOKENS }), netstat: async () => NETSTAT_DE });
  const local = await doctor.runChecks(p);
  assert.ok(local.some((r) => r.status === 'ok' && /not needed/.test(r.text)));
  assert.equal(p.calls.firewallRule, 0, 'firewall not queried for a loopback-only companion');
});

test('runChecks: mail sources that are enabled but incomplete fail; disabled ones are skipped', async (t) => {
  english(t);
  const broken = await doctor.runChecks(
    probes({
      decryptFile: async () => null,
      readConfig: () => JSON.stringify({ tokens: TOKENS, gmail: { enabled: true, user: '' }, outlook: { enabled: true, clientId: 'nope' } }),
    })
  );
  const text = doctor.formatReport(broken);
  assert.match(text, /FAIL {2}Gmail is enabled, but no secrets are stored/);
  assert.match(text, /FAIL {2}Gmail is enabled, but the address or the app password is missing/);
  assert.match(text, /FAIL {2}Outlook is enabled, but the application ID is missing or invalid/);

  const signedOut = await doctor.runChecks(probes({ decryptFile: async (f) => (f === 'secrets.bin' ? JSON.stringify({ gmailAppPassword: 'x' }) : null) }));
  assert.match(doctor.formatReport(signedOut), /FAIL {2}Outlook: not signed in/);

  const offline = await doctor.runChecks(probes({ imapReachable: async () => false, tlsReachable: async () => false }));
  assert.match(doctor.formatReport(offline), /FAIL {2}Cannot reach imap\.gmail\.com:993/);
  assert.match(doctor.formatReport(offline), /FAIL {2}Cannot reach graph\.microsoft\.com/);

  const p = probes({ readConfig: () => JSON.stringify({ tokens: TOKENS }) });
  const off = await doctor.runChecks(p);
  assert.match(doctor.formatReport(off), /OK {4}Gmail not set up/);
  assert.match(doctor.formatReport(off), /OK {4}Outlook not set up/);
  assert.equal(p.calls.imap + p.calls.tls, 0, 'no network for sources that are not set up');
});

test('runChecks: secrets that DPAPI cannot decrypt are FAIL', async (t) => {
  english(t);
  const results = await doctor.runChecks(
    probes({
      decryptFile: async () => {
        throw new Error('The data is invalid.');
      },
    })
  );
  assert.ok(results.some((r) => r.status === 'fail' && /cannot be decrypted with DPAPI/.test(r.text)));
});

test('runChecks: without a configuration only Node and the config are checked', async (t) => {
  english(t);
  const results = await doctor.runChecks(probes({ readConfig: () => null }));
  assert.deepEqual(statuses(results), ['ok', 'fail']);
  assert.equal(doctor.summarize(results).exitCode, 1);
});

test('runChecks: Windows-only checks are skipped elsewhere', async (t) => {
  english(t);
  const results = await doctor.runChecks(probes({ platform: 'linux' }));
  const text = doctor.formatReport(results);
  assert.match(text, /WARN {2}DPAPI: skipped, Windows only/);
  assert.match(text, /WARN {2}Autostart task: skipped, Windows only/);
  assert.match(text, /WARN {2}Firewall rule: skipped, Windows only/);
});

test('every doctor string exists in English and German', () => {
  const src = require('node:fs').readFileSync(require.resolve('../src/doctor.js'), 'utf8');
  const keys = [...new Set([...src.matchAll(/t\('(doctor\.[\w.]+)'/g)].map((m) => m[1]))];
  assert.ok(keys.length > 40);
  for (const k of keys) {
    assert.ok(i18n.STRINGS.en[k], `en: ${k}`);
    assert.ok(i18n.STRINGS.de[k], `de: ${k}`);
  }
});

test('imapGreeting: "* OK" is reachable; a close without a greeting answers false instead of never settling', async () => {
  // Plain TCP on loopback stands in for the TLS socket: imapGreeting only reads the stream
  const net = require('node:net');
  const greetWith = async (reply) => {
    const server = net.createServer((s) => (reply ? s.end(reply) : s.end()));
    await new Promise((r) => server.listen(0, '127.0.0.1', r));
    try {
      const socket = net.connect(server.address().port, '127.0.0.1');
      const timeout = new Promise((r) => setTimeout(() => r('never settled'), 2000).unref());
      return await Promise.race([doctor.imapGreeting(socket), timeout]);
    } finally {
      server.close();
    }
  };
  assert.equal(await greetWith('* OK Gimap ready\r\n'), true);
  assert.equal(await greetWith('-ERR not imap\r\n'), false);
  assert.equal(await greetWith(null), false);
});
