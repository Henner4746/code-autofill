'use strict';

// The companion log (console of the scheduled task) must never contain a full code, a subject or message text.

const test = require('node:test');
const assert = require('node:assert/strict');
const http = require('node:http');
const { once } = require('node:events');
const { ingest, redactCode } = require('../src/ingest');
const { startServer } = require('../src/server');
const { CodeStore } = require('../src/store');
const i18n = require('../src/i18n');

const METHODS = ['log', 'info', 'warn', 'error', 'debug', 'trace'];

/** Runs fn with every console method captured; returns everything that was printed. */
async function captureConsole(fn) {
  const saved = Object.fromEntries(METHODS.map((m) => [m, console[m]]));
  const lines = [];
  for (const m of METHODS) console[m] = (...args) => lines.push(args.map(String).join(' '));
  try {
    await fn();
  } finally {
    Object.assign(console, saved);
  }
  return lines.join('\n');
}

const SMS = {
  source: 'sms',
  from: '+4917612345678',
  text: 'Your Example verification code is 483920. Secret phrase purple-otter-42. Do not share it.',
};
const MAIL = {
  source: 'gmail',
  id: 'redaction-1',
  from: 'no-reply@accounts.google.com',
  fromName: 'Google',
  subject: 'Your verification code 715263',
  text: 'Hello, private sentence lilac-beaver-77. Your code: 715263',
  authResults: ['mx.google.com; dkim=pass header.d=accounts.google.com; dmarc=pass header.from=accounts.google.com'],
};
const SPAM = {
  source: 'outlook',
  id: 'redaction-2',
  from: 'alerts@example.net',
  subject: 'Login code 902817 inside',
  text: 'Junk folder body marked teal-heron-13, code 902817',
  spam: true,
};

function assertClean(out, { code, secrets }) {
  assert.ok(out.includes(redactCode(code)), `the redacted code should be logged:\n${out}`);
  assert.ok(!out.includes(code), `the full code leaked into the log:\n${out}`);
  for (const s of secrets) assert.ok(!out.includes(s), `message text "${s}" leaked into the log:\n${out}`);
}

test('redactCode keeps only the first 2 characters', () => {
  assert.equal(redactCode('483920'), '48••••');
  assert.equal(redactCode('AB12CD34'), 'AB••••');
  assert.equal(redactCode(''), '••••');
});

for (const lang of ['en', 'de']) {
  test(`ingest never logs the code or the message text (${lang})`, async (t) => {
    const before = i18n.getLang();
    i18n.setLang(lang);
    t.after(() => i18n.setLang(before));

    const store = new CodeStore();
    const out = await captureConsole(() => {
      // Default logger is console
      assert.ok(ingest(store, { ...SMS }));
      assert.ok(ingest(store, { ...MAIL }));
      assert.ok(ingest(store, { ...SPAM }));
    });
    assertClean(out, { code: '483920', secrets: ['purple-otter-42', 'Secret phrase', SMS.text] });
    assertClean(out, { code: '715263', secrets: ['lilac-beaver-77', MAIL.subject, 'Hello, private'] });
    assertClean(out, { code: '902817', secrets: ['teal-heron-13', SPAM.subject] });
  });
}

test('an SMS posted to the server is not logged in clear', async (t) => {
  const store = new CodeStore();
  const cfg = { host: '127.0.0.1', port: 0, tokens: { extension: 'ext-token-0123456789abcdef', phone: 'phone-token-0123456789abcdef' } };
  let srv;
  const out = await captureConsole(async () => {
    srv = startServer({ cfg, store, onNudge() {}, status: () => ({ sources: [], codes: 0 }), log: console });
    await once(srv.server, 'listening');
    const port = srv.server.address().port;
    const body = JSON.stringify({ from: '+4915112345678', text: 'Code 640215 for Example. Body marker amber-lynx-55.' });
    const status = await new Promise((resolve, reject) => {
      const req = http.request(
        { host: '127.0.0.1', port, method: 'POST', path: '/api/sms', headers: { authorization: `Bearer ${cfg.tokens.phone}`, 'content-type': 'application/json' } },
        (res) => {
          res.resume();
          res.on('end', () => resolve(res.statusCode));
        }
      );
      req.on('error', reject);
      req.end(body);
    });
    assert.equal(status, 200);
  });
  t.after(async () => {
    srv.wss.close();
    srv.server.closeAllConnections?.();
    await new Promise((r) => srv.server.close(r));
  });
  assertClean(out, { code: '640215', secrets: ['amber-lynx-55', 'Body marker'] });
});
