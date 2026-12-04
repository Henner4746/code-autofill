'use strict';

// Used-state sync between the extension and the companion: a code filled in or copied here is reported
// with POST /api/codes/:id/used while the companion is connected; a {type:"used"} event from the companion
// greys the code out here and clears its OS notification. Also covers the per-site "don't auto-submit"
// list that content.js stores through the service worker. Stubbed fetch and WebSocket, no browser needed.

const test = require('node:test');
const assert = require('node:assert/strict');
const { MIN, area, startWorker, code, assertNoCodesOutsideSession, openSocket } = require('./worker-harness.js');

const UUID = '6f1c2a7e-3b0d-4d5e-9a51-2c8f7b4e1d90';
const TAB = { id: 7, url: 'https://login.contoso.test/verify' };

/** fetch stub that records every request and answers with `status` (or throws when status is an Error) */
function fetchRecorder(status = 200) {
  const calls = [];
  const fn = async (url, opts = {}) => {
    calls.push({ url, method: opts.method, headers: { ...(opts.headers || {}) } });
    if (status instanceof Error) throw status;
    return { ok: status >= 200 && status < 300, status, json: async () => ({ ok: status === 200 }) };
  };
  return { calls, fn };
}

async function settle(w, rounds = 8) {
  for (let i = 0; i < rounds; i++) await w.flush();
}

/** Worker with the companion token set and the socket open; `push` delivers a server message */
async function connectedWorker({ clock, fetch, session = area() }) {
  const local = area({ token: 'ext-token', port: 47823 });
  const w = startWorker({ session, local, clock, fetch, tabs: { [TAB.id]: TAB.url } });
  await w.ready();
  const ws = await openSocket(w);
  const push = async (msg) => {
    ws.onmessage({ data: JSON.stringify(msg) });
    await settle(w);
  };
  return { w, ws, push, local };
}

test('a companion code filled in on a page is reported with POST /api/codes/:id/used', async () => {
  const clock = { now: 10_000_000_000 };
  const f = fetchRecorder(200);
  const { w, ws, push } = await connectedWorker({ clock, fetch: f.fn });
  await push({ type: 'code', code: code(UUID, {}, clock.now) });

  const r = await w.send({ type: 'used', id: UUID }, { tab: TAB, frameId: 0 });
  assert.deepEqual(r, { ok: true });
  await settle(w);

  assert.equal(f.calls.length, 1);
  assert.equal(f.calls[0].method, 'POST');
  assert.equal(f.calls[0].url, `http://127.0.0.1:47823/api/codes/${UUID}/used`);
  assert.equal(f.calls[0].headers.Authorization, 'Bearer ext-token');
  assert.ok(!f.calls[0].url.includes('ext-token'), 'token goes in the header, not the URL');
  assert.equal(w.session.data.codes[0].used, true);
  assert.ok(w.notifications.cleared.includes(`code-${UUID}`));
  assert.ok(!ws.sent.some((m) => m.type === 'used'), 'no WebSocket report when the POST worked');
  assertNoCodesOutsideSession(w);
});

test('a code copied in the popup is reported too, and the pages drop it from their bars', async () => {
  const clock = { now: 11_000_000_000 };
  const f = fetchRecorder(200);
  const { w, push } = await connectedWorker({ clock, fetch: f.fn });
  await push({ type: 'code', code: code(UUID, {}, clock.now) });
  await w.send({ type: 'otp-field', hostname: 'login.contoso.test' }, { tab: TAB, frameId: 0 });
  await settle(w);
  w.tabMessages.length = 0;

  // The popup has no sender tab
  await w.send({ type: 'used', id: UUID }, {});
  await settle(w);
  assert.equal(f.calls.length, 1);
  assert.match(f.calls[0].url, /\/api\/codes\/6f1c2a7e-[0-9a-f-]+\/used$/);
  const sent = w.tabMessages.filter((m) => m.msg.type === 'codes');
  assert.ok(sent.length >= 1, 'the open code-field tab got the update');
  assert.equal(sent.at(-1).msg.codes.find((c) => c.id === UUID).used, true);
});

test('nothing is reported while the companion is not connected', async () => {
  const clock = { now: 12_000_000_000 };
  const f = fetchRecorder(200);
  const session = area({ codes: [{ ...code(UUID, {}, clock.now), fromCompanion: true }] });
  const local = area({ token: 'ext-token', port: 47823 });
  const w = startWorker({ session, local, clock, fetch: f.fn });
  await w.ready();
  await settle(w); // the socket is created but never opens
  await w.send({ type: 'used', id: UUID }, { tab: TAB });
  await settle(w);
  assert.equal(f.calls.length, 0);
  assert.equal(session.data.codes[0].used, true, 'still marked used locally');
});

test('codes the extension read from mail itself are not reported to the companion', async () => {
  const clock = { now: 13_000_000_000 };
  const f = fetchRecorder(200);
  const session = area({ codes: [code('gmail:abc', { source: 'gmail' }, clock.now)] });
  const { w } = await connectedWorker({ clock, fetch: f.fn, session });
  await w.send({ type: 'used', id: 'gmail:abc' }, { tab: TAB });
  await settle(w);
  assert.equal(f.calls.length, 0);
  assert.equal(session.data.codes.find((c) => c.id === 'gmail:abc').used, true);
});

test('a failed POST falls back to the WebSocket report; a 404 does not', async () => {
  const clock = { now: 14_000_000_000 };
  const down = fetchRecorder(new TypeError('Failed to fetch'));
  const a = await connectedWorker({ clock, fetch: down.fn });
  await a.push({ type: 'code', code: code(UUID, {}, clock.now) });
  await a.w.send({ type: 'used', id: UUID }, { tab: TAB });
  await settle(a.w);
  assert.equal(down.calls.length, 1);
  assert.deepEqual(a.ws.sent.filter((m) => m.type === 'used'), [{ type: 'used', id: UUID }]);

  const gone = fetchRecorder(404);
  const b = await connectedWorker({ clock, fetch: gone.fn });
  await b.push({ type: 'code', code: code(UUID, {}, clock.now) });
  await b.w.send({ type: 'used', id: UUID }, { tab: TAB });
  await settle(b.w);
  assert.equal(gone.calls.length, 1);
  assert.ok(!b.ws.sent.some((m) => m.type === 'used'), 'code_not_found: nothing left to sync');
});

test('a {type:"used"} event from the companion marks the code used and clears its notification', async () => {
  const clock = { now: 15_000_000_000 };
  const f = fetchRecorder(200);
  const { w, push } = await connectedWorker({ clock, fetch: f.fn });
  await push({ type: 'code', code: code(UUID, {}, clock.now) });
  await w.send({ type: 'otp-field', hostname: 'login.contoso.test' }, { tab: TAB, frameId: 0 });
  await settle(w);
  assert.ok(w.notifications.created.some((n) => n.id === `code-${UUID}`), 'notification shown on arrival');
  w.tabMessages.length = 0;

  clock.now += MIN;
  await push({ type: 'used', id: UUID });
  assert.equal(w.session.data.codes[0].used, true);
  assert.ok(w.notifications.cleared.includes(`code-${UUID}`));
  assert.equal(f.calls.length, 0, 'an event from the companion is not echoed back');
  const update = w.tabMessages.filter((m) => m.msg.type === 'codes').at(-1);
  assert.ok(update, 'pages are told so their bars drop the code');
  assert.equal(update.msg.codes[0].used, true);

  const r = await w.send({ type: 'status' });
  assert.equal(r.codes[0].used, true, 'the popup shows it greyed out');
});

test('used events for unknown ids or malformed messages change nothing', async () => {
  const clock = { now: 16_000_000_000 };
  const { w, push } = await connectedWorker({ clock, fetch: fetchRecorder(200).fn });
  await push({ type: 'code', code: code(UUID, {}, clock.now) });
  await push({ type: 'used', id: 'no-such-id' });
  await push({ type: 'used', id: { evil: true } });
  await push({ type: 'used' });
  assert.equal(w.session.data.codes[0].used, false);
});

test('hello with an already used code clears its notification', async () => {
  const clock = { now: 17_000_000_000 };
  const { w, push } = await connectedWorker({ clock, fetch: fetchRecorder(200).fn });
  await push({ type: 'hello', client: 'extension', codes: [code(UUID, { used: true }, clock.now)] });
  assert.ok(w.notifications.cleared.includes(`code-${UUID}`));
  const r = await w.send({ type: 'get-codes' }, { tab: TAB });
  assert.equal(r.codes[0].used, true);
});

// ------------------------------------------------------------------ per-site "don't auto-submit"

test('"don\'t auto-submit on this site" stores the registrable domain of the tab in storage.local', async () => {
  const clock = { now: 18_000_000_000 };
  const local = area();
  const session = area({ codes: [code('sms:1', {}, clock.now - MIN)] });
  const w = startWorker({ local, session, clock, tabs: { [TAB.id]: TAB.url } });
  await w.ready();

  const r = await w.send({ type: 'no-auto-submit', site: 'evil.example' }, { tab: TAB, frameId: 0 });
  assert.deepEqual(r, { ok: true, site: 'contoso.test' }, 'the site comes from the tab URL, not from the message');
  assert.deepEqual(local.data.noAutoSubmitSites, ['contoso.test']);

  // Adding it twice keeps one entry; the codes reach the content scripts as filled in, but not submitted, here
  await w.send({ type: 'no-auto-submit' }, { tab: { id: 7, url: 'https://www.contoso.test/' } });
  assert.deepEqual(local.data.noAutoSubmitSites, ['contoso.test']);
  const codes = await w.send({ type: 'get-codes' }, { tab: TAB });
  assert.equal(codes.site, 'contoso.test');
  assert.equal(codes.codes[0].view.autoFill, true);
  assert.equal(codes.codes[0].view.autoSubmit, false);
  const elsewhere = await w.send({ type: 'get-codes' }, { tab: { id: 8, url: 'https://contoso.example/' } });
  assert.equal(elsewhere.codes[0].view.foreign, true);
  assertNoCodesOutsideSession(w);
});

test('"don\'t auto-submit" is refused without a tab or for pages without a registrable domain', async () => {
  const local = area();
  const w = startWorker({ local, clock: { now: 19_000_000_000 } });
  await w.ready();
  assert.deepEqual(await w.send({ type: 'no-auto-submit' }, {}), { ok: false, site: null });
  assert.deepEqual(await w.send({ type: 'no-auto-submit' }, { tab: { id: 1, url: 'http://localhost:3000/' } }), { ok: false, site: null });
  assert.equal(local.writes.length, 0);
});
