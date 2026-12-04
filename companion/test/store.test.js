'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const { CodeStore, TTL_MS } = require('../src/store');

function clock(start = 1_800_000_000_000) {
  const c = { t: start, now: () => c.t };
  return c;
}
const entry = (over = {}) => ({ code: '482913', source: 'sms', from: 'Microsoft', domains: ['live.com'], confidence: 1, ...over });

test('TTL is 10 minutes', () => {
  assert.equal(TTL_MS, 10 * 60 * 1000);
});

test('a code is gone exactly 10 minutes after it was received', () => {
  const c = clock();
  const store = new CodeStore({ now: c.now });
  const item = store.add(entry({ receivedAt: c.t }));
  assert.equal(item.expiresAt, c.t + TTL_MS);
  c.t += TTL_MS - 1;
  assert.equal(store.recent().length, 1);
  c.t += 1;
  assert.equal(store.recent().length, 0);
});

test('nothing about an expired code stays in memory', () => {
  const c = clock();
  const store = new CodeStore({ now: c.now });
  store.add(entry({ code: '918273', preview: 'Code 918273', dedupeKey: 'sms|msg-1' }));
  c.t += TTL_MS;
  store.prune();
  assert.equal(store.codes.size, 0);
  assert.equal(store.seen.size, 0);
});

test('dedupe keys do not hold the code in clear text', () => {
  const store = new CodeStore({ now: clock().now });
  store.add(entry({ code: '918273' }));
  for (const k of store.seen.keys()) assert.ok(!k.includes('918273'));
});

test('a message older than 10 minutes is not stored', () => {
  const c = clock();
  const store = new CodeStore({ now: c.now });
  assert.equal(store.add(entry({ receivedAt: c.t - TTL_MS })), null);
  assert.equal(store.recent().length, 0);
});

test('a timestamp from the future does not extend the lifetime', () => {
  const c = clock();
  const store = new CodeStore({ now: c.now });
  const item = store.add(entry({ receivedAt: c.t + 60 * 60 * 1000 }));
  assert.equal(item.expiresAt, c.t + TTL_MS);
  c.t += TTL_MS;
  assert.equal(store.recent().length, 0);
});

test('the same message is only stored once while it is valid', () => {
  const c = clock();
  const store = new CodeStore({ now: c.now });
  assert.ok(store.add(entry({ dedupeKey: 'gmail|42' })));
  assert.equal(store.add(entry({ dedupeKey: 'gmail|42' })), null);
});

test('markUsed and events work with the injected clock', () => {
  const c = clock();
  const store = new CodeStore({ now: c.now });
  const events = [];
  store.on('code', () => events.push('code'));
  store.on('used', () => events.push('used'));
  const item = store.add(entry());
  assert.equal(store.markUsed(item.id).used, true);
  c.t += TTL_MS;
  assert.equal(store.markUsed(item.id), undefined);
  assert.deepEqual(events, ['code', 'used']);
});

test('nothing is written to disk', (t) => {
  const writers = ['writeFile', 'writeFileSync', 'appendFile', 'appendFileSync', 'createWriteStream', 'open', 'openSync', 'mkdir', 'mkdirSync', 'rename', 'renameSync', 'copyFile', 'copyFileSync'];
  const calls = [];
  for (const name of writers) t.mock.method(fs, name, (...args) => calls.push([name, String(args[0])]));
  for (const name of ['writeFile', 'appendFile', 'open', 'mkdir', 'rename', 'copyFile']) {
    t.mock.method(fs.promises, name, async (...args) => calls.push([`promises.${name}`, String(args[0])]));
  }
  const c = clock();
  const store = new CodeStore({ now: c.now });
  for (let i = 0; i < 50; i++) store.add(entry({ code: String(100000 + i), dedupeKey: `sms|${i}` }));
  store.markUsed(store.recent()[0].id);
  c.t += TTL_MS;
  store.recent();
  assert.deepEqual(calls, []);
  // and the module does not even load fs
  const src = fs.readFileSync(require.resolve('../src/store'), 'utf8');
  assert.ok(!/require\(['"](node:)?fs/.test(src), 'store.js must not use fs');
});

test('markUsed is idempotent: one event, usedAt is kept', () => {
  const c = clock();
  const store = new CodeStore({ now: c.now });
  const events = [];
  store.on('used', (item) => events.push(item.id));
  const item = store.add(entry());
  assert.equal(item.used, false);
  assert.equal(item.usedAt, null);
  c.t += 1000;
  store.markUsed(item.id);
  const usedAt = item.usedAt;
  assert.equal(usedAt, c.t);
  c.t += 1000;
  assert.equal(store.markUsed(item.id), item);
  assert.equal(item.usedAt, usedAt);
  assert.deepEqual(events, [item.id]);
});

test('unknown ids are not marked and emit nothing', () => {
  const store = new CodeStore({ now: clock().now });
  let fired = false;
  store.on('used', () => (fired = true));
  store.add(entry());
  assert.equal(store.markUsed('nope'), undefined);
  assert.equal(store.markUsed(''), undefined);
  assert.equal(fired, false);
});

test('a used code still expires 10 minutes after it was received', () => {
  const c = clock();
  const store = new CodeStore({ now: c.now });
  const item = store.add(entry({ receivedAt: c.t }));
  c.t += 60_000;
  store.markUsed(item.id);
  assert.equal(store.recent()[0].used, true);
  c.t = item.receivedAt + TTL_MS - 1;
  assert.equal(store.recent().length, 1);
  c.t += 1;
  assert.equal(store.recent().length, 0);
  assert.equal(store.codes.size, 0);
  assert.equal(store.markUsed(item.id), undefined);
});
