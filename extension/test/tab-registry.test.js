'use strict';

// Tests for the service worker's list of tabs waiting for a code (background.js): a tab stops waiting when
// its documents went away (navigation to another document), when the content script reports that the code
// field is gone, or when it is closed. A same-document navigation (pushState, #hash) keeps it waiting.
// While no tab waits, the worker has no tabs.onUpdated listener (it would wake it on every page load), and no
// tabs.onRemoved listener unless a tab holds the popup's "don't auto-submit" offer (it would wake it on every
// closed tab).

const test = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const { startWorker } = require('./worker-harness.js');

const settle = async (w) => {
  for (let i = 0; i < 8; i++) await w.flush();
};

const URL_A = 'https://login.contoso.test/verify';
const top = (documentId, url = URL_A, tabId = 5) => ({ tab: { id: tabId, url }, frameId: 0, documentId });
// Values from the worker's realm, as plain values of this one (for deepEqual)
const inWorker = (w, expr) => {
  const v = vm.runInContext(expr, w.ctx);
  return v && typeof v === 'object' && typeof v.then !== 'function' ? JSON.parse(JSON.stringify(v)) : v;
};
const updated = (w, tabId, change) => {
  for (const fn of [...w.ctx.chrome.tabs.onUpdated.listeners]) fn(tabId, change, { id: tabId });
};
const waiting = (w) => inWorker(w, '[...otpTabs.keys()]');

async function waitingWorker(documents = new Set(['doc-a'])) {
  const w = startWorker({ clock: { now: 5_000_000_000 }, tabs: { 5: URL_A }, documents });
  await w.ready();
  await settle(w);
  await w.send({ type: 'otp-field', hostname: 'login.contoso.test' }, top('doc-a'));
  await settle(w);
  return w;
}

const listening = (w) => [w.ctx.chrome.tabs.onUpdated.listeners.length, w.ctx.chrome.tabs.onRemoved.listeners.length];

test('no tabs.onUpdated or tabs.onRemoved listener while no tab waits for a code', async () => {
  const w = startWorker({ clock: { now: 5_000_000_000 } });
  await w.ready();
  await settle(w);
  assert.deepEqual(listening(w), [0, 0]);
});

test('both tab listeners while a tab waits; none once its field is gone', async () => {
  const w = await waitingWorker();
  assert.deepEqual(listening(w), [1, 1]);
  await w.send({ type: 'otp-field-gone' }, top('doc-a'));
  await settle(w);
  assert.deepEqual(listening(w), [0, 0]);
});

test('the popup offer not to auto-submit keeps only tabs.onRemoved, until the tab closes or the offer runs out', async () => {
  const clock = { now: 5_000_000_000 };
  const w = startWorker({ clock, tabs: { 5: URL_A, 6: URL_A } });
  await w.ready();
  await settle(w);
  await w.send({ type: 'otp-field', hostname: 'login.contoso.test' }, top('doc-a'));
  await w.send({ type: 'auto-submitted' }, top('doc-a'));
  await w.send({ type: 'otp-field-gone' }, top('doc-a'));
  await settle(w);
  assert.deepEqual(listening(w), [0, 1]);
  for (const fn of [...w.ctx.chrome.tabs.onRemoved.listeners]) fn(5);
  await settle(w);
  assert.deepEqual(listening(w), [0, 0]);

  await w.send({ type: 'auto-submitted' }, top('doc-c', URL_A, 6));
  await settle(w);
  assert.deepEqual(listening(w), [0, 1]);
  assert.ok(w.alarms.has('keepalive'));
  clock.now += 10 * 60_000 + 1;
  w.fire('keepalive');
  await settle(w);
  assert.deepEqual(listening(w), [0, 0]);
  assert.equal(w.alarms.has('keepalive'), false);
});

test('a worker restarted while a tab waits starts without tab listeners and registers them again on demand', async () => {
  const w = await waitingWorker();
  assert.deepEqual(listening(w), [1, 1]);
  // The registry lives in memory: the new worker knows no waiting tab, so it must not keep either listener
  const w2 = startWorker({ clock: { now: 5_000_060_000 }, tabs: { 5: URL_A }, session: w.session, alarms: w.alarms });
  await w2.ready();
  await settle(w2);
  assert.deepEqual(listening(w2), [0, 0]);
  await w2.send({ type: 'otp-field', hostname: 'login.contoso.test' }, top('doc-a'));
  await settle(w2);
  assert.deepEqual(listening(w2), [1, 1]);
  for (const fn of [...w2.ctx.chrome.tabs.onRemoved.listeners]) fn(5);
  await settle(w2);
  assert.deepEqual(listening(w2), [0, 0]);
});

test('navigating to another document: the tab stops waiting, the keepalive alarm and the listener go', async () => {
  const documents = new Set(['doc-a']);
  const w = await waitingWorker(documents);
  assert.deepEqual(waiting(w), [5]);
  assert.ok(w.alarms.has('keepalive'));
  assert.equal(w.ctx.chrome.tabs.onUpdated.listeners.length, 1);

  // Navigation starts: the old document is still there until the new one commits
  updated(w, 5, { status: 'loading', url: 'https://www.contoso.test/home' });
  await settle(w);
  assert.deepEqual(waiting(w), [5]);

  // The new document replaced it
  documents.delete('doc-a');
  updated(w, 5, { status: 'complete' });
  await settle(w);
  assert.deepEqual(waiting(w), []);
  assert.equal(w.alarms.has('keepalive'), false);
  assert.equal(w.ctx.chrome.tabs.onUpdated.listeners.length, 0);
  // The check asked the registered document, nothing else
  const pings = w.tabMessages.filter((m) => m.msg.type === 'alive');
  assert.ok(pings.length >= 1);
  assert.ok(pings.every((m) => m.tabId === 5 && m.documentId === 'doc-a'));
});

test('after navigating away, focusing a field does not start the mailbox polling again', async () => {
  const documents = new Set(['doc-a']);
  const w = await waitingWorker(documents);
  documents.clear();
  updated(w, 5, { status: 'complete', url: 'https://www.contoso.test/home' });
  await settle(w);
  inWorker(w, 'burst.until = 0'); // the first burst is over
  const gen = inWorker(w, 'burst.gen');
  await w.send({ type: 'get-codes' }, top('doc-b', 'https://www.contoso.test/home'));
  await settle(w);
  assert.equal(inWorker(w, 'burst.gen'), gen);
});

test('a same-document navigation (pushState, #hash) keeps the tab waiting', async () => {
  const w = await waitingWorker();
  updated(w, 5, { status: 'loading', url: 'https://login.contoso.test/verify/step2' });
  updated(w, 5, { status: 'complete' });
  updated(w, 5, { url: 'https://login.contoso.test/verify/step2#code' });
  await settle(w);
  assert.deepEqual(waiting(w), [5]);
  assert.ok(w.alarms.has('keepalive'));
  // A focus there still starts the mail polling again once the first burst is over
  inWorker(w, 'burst.until = 0');
  const gen = inWorker(w, 'burst.gen');
  await w.send({ type: 'get-codes' }, top('doc-a'));
  assert.equal(inWorker(w, 'burst.gen'), gen + 1);
});

test('updates of other tabs and title changes are ignored', async () => {
  const w = await waitingWorker(new Set());
  updated(w, 7, { status: 'complete' });
  updated(w, 5, { title: 'Verify' });
  await settle(w);
  assert.deepEqual(waiting(w), [5]);
  assert.equal(w.tabMessages.filter((m) => m.msg.type === 'alive').length, 0);
});

test('the content script reports the code field gone: the tab stops waiting', async () => {
  const w = await waitingWorker();
  const r = await w.send({ type: 'otp-field-gone' }, top('doc-a'));
  assert.deepEqual(r, { ok: true });
  await settle(w);
  assert.deepEqual(waiting(w), []);
  assert.equal(w.alarms.has('keepalive'), false);
  assert.equal(w.ctx.chrome.tabs.onUpdated.listeners.length, 0);
  // It shows up again: waiting again
  await w.send({ type: 'otp-field', hostname: 'login.contoso.test' }, top('doc-a'));
  await settle(w);
  assert.deepEqual(waiting(w), [5]);
  assert.ok(w.alarms.has('keepalive'));
});

test('a late "gone" from the previous document does not drop the new one', async () => {
  const w = await waitingWorker(new Set(['doc-a', 'doc-b']));
  await w.send({ type: 'otp-field', hostname: 'login.contoso.test' }, top('doc-b')); // next page, same frame
  await w.send({ type: 'otp-field-gone' }, top('doc-a')); // pagehide of the old page arrives late
  await settle(w);
  assert.deepEqual(waiting(w), [5]);
});

test('one of two frames loses its field: the tab still waits for the other', async () => {
  const w = await waitingWorker(new Set(['doc-a', 'frame-doc']));
  const frame = { tab: { id: 5, url: URL_A }, frameId: 3, documentId: 'frame-doc' };
  await w.send({ type: 'otp-field', hostname: 'auth.contoso.test' }, frame);
  await w.send({ type: 'otp-field-gone' }, top('doc-a'));
  await settle(w);
  assert.deepEqual(waiting(w), [5]);
  assert.deepEqual(inWorker(w, '[...otpTabs.get(5).keys()]'), [3]);
  await w.send({ type: 'otp-field-gone' }, frame);
  await settle(w);
  assert.deepEqual(waiting(w), []);
});

test('a subframe that moved on is dropped at the next update of its tab, the top frame stays', async () => {
  const documents = new Set(['doc-a', 'frame-doc']);
  const w = await waitingWorker(documents);
  await w.send({ type: 'otp-field', hostname: 'auth.contoso.test' }, { tab: { id: 5, url: URL_A }, frameId: 3, documentId: 'frame-doc' });
  documents.delete('frame-doc');
  updated(w, 5, { status: 'complete' });
  await settle(w);
  assert.deepEqual(inWorker(w, '[...otpTabs.get(5).keys()]'), [0]);
});

test('a discarded or closed tab stops waiting', async () => {
  const w = await waitingWorker();
  updated(w, 5, { discarded: true });
  await settle(w);
  assert.deepEqual(waiting(w), []);
  assert.equal(w.ctx.chrome.tabs.onUpdated.listeners.length, 0);

  const w2 = await waitingWorker();
  for (const fn of w2.ctx.chrome.tabs.onRemoved.listeners) fn(5);
  await settle(w2);
  assert.deepEqual(waiting(w2), []);
  assert.equal(w2.ctx.chrome.tabs.onUpdated.listeners.length, 0);
  assert.equal(w2.alarms.has('keepalive'), false);
});

test('codes still reach a waiting tab after a same-document navigation', async () => {
  const w = await waitingWorker();
  updated(w, 5, { status: 'loading', url: 'https://login.contoso.test/verify#2' });
  await settle(w);
  w.tabMessages.length = 0;
  await inWorker(w, 'broadcastCodes()');
  await settle(w);
  assert.deepEqual(
    w.tabMessages.filter((m) => m.msg.type === 'codes').map((m) => [m.tabId, m.documentId]),
    [[5, 'doc-a']],
  );
});

test('codes go to the registered document; a failed send drops it, not a document that registered the frame again', async () => {
  const documents = new Set(['doc-a']);
  const w = await waitingWorker(documents);
  // While the codes are on their way, the frame moved on to doc-b, which reports its code field
  const send = w.ctx.chrome.tabs.sendMessage;
  w.ctx.chrome.tabs.sendMessage = async (tabId, msg, opts) => {
    if (msg.type === 'codes') {
      documents.delete('doc-a');
      documents.add('doc-b');
      await w.send({ type: 'otp-field', hostname: 'login.contoso.test' }, top('doc-b'));
    }
    return send(tabId, msg, opts);
  };
  w.tabMessages.length = 0;
  await inWorker(w, 'broadcastCodes()');
  await settle(w);
  const sent = w.tabMessages.filter((m) => m.msg.type === 'codes');
  assert.deepEqual(sent.map((m) => [m.tabId, m.documentId]), [[5, 'doc-a']]); // failed: doc-a is gone
  assert.deepEqual(inWorker(w, '[...otpTabs.get(5)]'), [[0, 'doc-b']]); // the new document still waits
  w.ctx.chrome.tabs.sendMessage = send;

  // The registered document itself is gone and nothing replaced it: dropped, the tab stops waiting
  documents.delete('doc-b');
  await inWorker(w, 'broadcastCodes()');
  await settle(w);
  assert.deepEqual(waiting(w), []);
});

test('a frame registered without a documentId still gets codes by its frameId', async () => {
  const w = startWorker({ clock: { now: 5_000_000_000 }, tabs: { 5: URL_A }, documents: new Set() });
  await w.ready();
  await settle(w);
  await w.send({ type: 'otp-field', hostname: 'login.contoso.test' }, { tab: { id: 5, url: URL_A }, frameId: 2 });
  await settle(w);
  w.tabMessages.length = 0;
  await inWorker(w, 'broadcastCodes()');
  await settle(w);
  assert.deepEqual(
    w.tabMessages.filter((m) => m.msg.type === 'codes').map((m) => [m.tabId, m.frameId, m.documentId]),
    [[5, 2, undefined]],
  );
  assert.deepEqual(waiting(w), [5]);
});
