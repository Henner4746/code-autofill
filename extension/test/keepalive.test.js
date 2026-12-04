'use strict';

// Tests for the service worker's idle behaviour in background.js: the 30-second keepalive alarm only runs
// while there is something to keep (companion token, codes, tabs waiting for a code), the 2-hour renewal
// alarm is created once, and the settings in storage.local are read once until they change.

const test = require('node:test');
const assert = require('node:assert/strict');
const { MIN, area, startWorker, code } = require('./worker-harness.js');

const settle = async (w) => {
  for (let i = 0; i < 6; i++) await w.flush();
};

test('nothing configured, no codes: no keepalive alarm, the worker may sleep', async () => {
  const w = startWorker({ clock: { now: 1_000_000_000 } });
  await w.ready();
  await settle(w);
  assert.equal(w.alarms.has('keepalive'), false);
  assert.equal(w.alarms.get('ms-renew').periodInMinutes, 120);
});

test('a companion token keeps the keepalive alarm running', async () => {
  const w = startWorker({ local: area({ token: 'ext-token' }), clock: { now: 1_000_000_000 } });
  await w.ready();
  await settle(w);
  assert.equal(w.alarms.get('keepalive').periodInMinutes, 0.5);
});

test('stored codes keep the alarm until they expired, a waiting tab until it is closed', async () => {
  const clock = { now: 2_000_000_000 };
  const w = startWorker({ session: area({ codes: [code('sms:1', {}, clock.now)] }), clock, tabs: { 5: 'https://login.contoso.test/' } });
  await w.ready();
  await settle(w);
  assert.ok(w.alarms.has('keepalive'), 'codes to purge');

  await w.send({ type: 'otp-field', hostname: 'login.contoso.test' }, { tab: { id: 5, url: 'https://login.contoso.test/' }, frameId: 0 });
  clock.now += 11 * MIN;
  w.fire('keepalive');
  await settle(w);
  assert.ok(w.alarms.has('keepalive'), 'the code expired, but a tab still waits for one');

  for (const fn of w.ctx.chrome.tabs.onRemoved.listeners) fn(5);
  await settle(w);
  assert.equal(w.alarms.has('keepalive'), false);
});

test('the renewal alarm is not pushed back by a worker restart', async () => {
  const alarms = new Map();
  const w1 = startWorker({ alarms, clock: { now: 3_000_000_000 } });
  await settle(w1);
  const first = alarms.get('ms-renew');
  assert.ok(first);
  // The worker stops and starts again: the existing alarm (same alarm store) is left alone
  const w2 = startWorker({ alarms, clock: { now: 3_000_000_000 + 30 * MIN } });
  await settle(w2);
  assert.equal(alarms.get('ms-renew'), first);
});

test('settings are read from storage.local once until they change', async () => {
  const now = 4_000_000_000;
  const local = area({ autoSubmit: false });
  let reads = 0;
  const get = local.get.bind(local);
  local.get = (keys) => {
    reads++;
    return get(keys);
  };
  // A fresh, trusted code for the page: whether it is submitted on its own follows the setting
  const session = area({ codes: [code('sms:1', { domains: ['example.test'] }, now - MIN)] });
  const w = startWorker({ local, session, clock: { now } });
  await w.ready();
  const sender = { tab: { id: 9, url: 'https://example.test/' }, frameId: 0 };
  const r1 = await w.send({ type: 'get-codes' }, sender);
  const r2 = await w.send({ type: 'get-codes' }, sender);
  assert.equal(r1.codes[0].view.autoFill, true);
  assert.equal(r1.codes[0].view.autoSubmit, false);
  assert.equal(r2.codes[0].view.autoSubmit, false);
  assert.equal(reads, 1);

  local.data.autoSubmit = true;
  for (const fn of w.ctx.chrome.storage.onChanged.listeners) fn({ autoSubmit: { newValue: true } }, 'local');
  const r3 = await w.send({ type: 'get-codes' }, sender);
  assert.equal(r3.codes[0].view.autoSubmit, true);
  assert.equal(reads, 2);
});
