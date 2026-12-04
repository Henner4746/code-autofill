'use strict';

// Tests for the code state in background.js: codes are mirrored into chrome.storage.session, restored
// after a service-worker restart, purged after 10 minutes, and never written to storage.local or
// storage.sync. Also covers the OS notifications (cleared when used or expired, masked for spam or
// unverified codes). background.js runs in a vm context with a stubbed chrome API, no browser needed.

const test = require('node:test');
const assert = require('node:assert/strict');
const { MIN, area, startWorker, code, assertNoCodesOutsideSession, openSocket } = require('./worker-harness.js');

test('restart: codes from storage.session are restored, expired ones are dropped', async () => {
  const clock = { now: 1_000_000_000 };
  const now = clock.now;
  const session = area({
    codes: [
      code('fresh', {}, now - 2 * MIN),
      code('expired', { expiresAt: now - 1 }, now - 11 * MIN),
      // Claims a long life, but is older than 10 minutes: dropped anyway
      code('too-old', { expiresAt: now + 60 * MIN }, now - 10 * MIN - 1),
    ],
  });
  const w = startWorker({ session, clock });
  await w.ready();

  const r = await w.send({ type: 'get-codes' });
  assert.deepEqual(r.codes.map((c) => c.id), ['fresh']);
  assert.deepEqual(session.data.codes.map((c) => c.id), ['fresh']);
  assert.deepEqual(w.notifications.cleared.sort(), ['code-expired', 'code-too-old']);
  assert.equal(session.accessLevelCalls, 0, 'access level stays at TRUSTED_CONTEXTS');
  assertNoCodesOutsideSession(w);
});

test('a new code is mirrored into storage.session and survives a worker restart', async () => {
  const clock = { now: 2_000_000_000 };
  const session = area();
  const local = area({ token: 'ext-token', port: 47823 });
  const w1 = startWorker({ session, local, clock });
  await w1.ready();
  const ws = await openSocket(w1);
  ws.onmessage({ data: JSON.stringify({ type: 'code', code: code('sms:1', {}, clock.now) }) });
  await w1.flush();
  assert.deepEqual(session.data.codes.map((c) => c.id), ['sms:1']);

  // Service worker is stopped and started again: same session storage, fresh globals
  clock.now += 3 * MIN;
  const w2 = startWorker({ session, local, clock });
  await w2.ready();
  const r = await w2.send({ type: 'get-codes' });
  assert.deepEqual(r.codes.map((c) => c.id), ['sms:1']);
  assert.equal(r.codes[0].code, '482913');
  assertNoCodesOutsideSession(w1);
  assertNoCodesOutsideSession(w2);
  assert.equal(local.writes.length, 0, 'storage.local is never written by background.js');
});

test('expiry purge by the alarm removes the code and clears its notification', async () => {
  const clock = { now: 3_000_000_000 };
  const session = area({ codes: [code('sms:2', {}, clock.now)] });
  const w = startWorker({ session, clock });
  await w.ready();
  assert.equal(session.data.codes.length, 1);

  clock.now += 10 * MIN;
  w.fire('keepalive');
  await w.flush();
  await w.flush();
  assert.deepEqual(session.data.codes, []);
  assert.ok(w.notifications.cleared.includes('code-sms:2'));
  const r = await w.send({ type: 'get-codes' });
  assert.deepEqual(r.codes, []);
});

test('marking a code used persists the flag and clears its notification', async () => {
  const clock = { now: 4_000_000_000 };
  const session = area({ codes: [code('sms:3', {}, clock.now)] });
  const w = startWorker({ session, clock });
  await w.ready();
  const r = await w.send({ type: 'used', id: 'sms:3' }, { tab: { id: 7, url: 'https://login.contoso.test/' } });
  assert.deepEqual(r, { ok: true });
  assert.equal(session.data.codes[0].used, true);
  assert.ok(w.notifications.cleared.includes('code-sms:3'));
  assertNoCodesOutsideSession(w);
});

test('notifications: verified codes in clear text, spam and unverified codes masked', async () => {
  const clock = { now: 5_000_000_000 };
  const local = area({ token: 'ext-token' });
  const w = startWorker({ session: area(), local, clock });
  await w.ready();
  const ws = await openSocket(w);
  const push = (c) => ws.onmessage({ data: JSON.stringify({ type: 'code', code: c }) });

  push(code('gmail:ok', { source: 'gmail', verified: true, spam: false }, clock.now));
  push(code('gmail:spam', { source: 'gmail', verified: false, spam: true, autoSubmit: false }, clock.now));
  push(code('outlook:unverified', { source: 'outlook', verified: false, spam: false, autoSubmit: false }, clock.now));
  // Companion codes carry no trust flags: unknown sender -> no auto-submit -> masked
  push(code('sms:unknown', { serviceName: null, domains: [], autoSubmit: false }, clock.now));
  push(code('sms:known', {}, clock.now));
  await w.flush();

  const title = (id) => w.notifications.created.find((n) => n.id === `code-${id}`).title;
  assert.equal(title('gmail:ok'), 'Contoso: 482913');
  assert.equal(title('gmail:spam'), 'Contoso: 48••••');
  assert.equal(title('outlook:unverified'), 'Contoso: 48••••');
  assert.equal(title('sms:unknown'), 'Code: 48••••');
  assert.equal(title('sms:known'), 'Contoso: 482913');
  for (const n of w.notifications.created) assert.ok(!/48291\d/.test(n.message), 'code not repeated in the message');
});
