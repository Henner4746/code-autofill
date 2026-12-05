'use strict';

// The service worker decides for the pages: every code it hands to a content script or the popup carries `view`
// (does it belong to the tab's page, how it is shown, may it be filled in or submitted without a click), decided
// by codehop-core from the tab's top-level URL as Chrome reports it. A frame on another site, the page itself
// and the popup have no say. Also "Fill on this page": the frame gets the code only for the right page.

const test = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const { MIN, area, startWorker, code } = require('./worker-harness.js');

const NOW = 30_000_000_000;
const TAB = { id: 7, url: 'https://login.contoso.test/verify' };

function worker(codes, tabs = { [TAB.id]: TAB.url }) {
  return startWorker({ session: area({ codes }), clock: { now: NOW }, tabs });
}

test('the WebAssembly core is ready before the first answer, and its start time is recorded', async () => {
  const w = worker([]);
  await w.ready();
  const coreMs = vm.runInContext('self.CACore.initMs', w.ctx);
  assert.equal(typeof coreMs, 'number');
  assert.ok(coreMs >= 0);
});

test('codes for a page carry the core\'s decisions for the tab\'s URL', async () => {
  const w = worker([code('sms:match', {}, NOW - MIN), code('sms:other', { domains: ['fabrikam.test'] }, NOW - MIN), code('sms:old', {}, NOW - 6 * MIN)]);
  await w.ready();
  const r = await w.send({ type: 'otp-field', hostname: 'login.contoso.test' }, { tab: TAB, frameId: 0 });
  assert.equal(r.site, 'contoso.test');
  const view = Object.fromEntries(r.codes.map((c) => [c.id, c.view]));
  assert.deepEqual(view['sms:match'], {
    match: true,
    foreign: false,
    display: '482913',
    masked: '••••13',
    groups: ['482', '913'],
    autoFill: true,
    autoSubmit: true,
    deadline: NOW - MIN + 10 * MIN,
  });
  assert.equal(view['sms:other'].foreign, true);
  assert.equal(view['sms:other'].display, '••••13');
  assert.equal(view['sms:other'].autoFill, false);
  assert.equal(view['sms:old'].match, true);
  assert.equal(view['sms:old'].autoFill, false, 'older than 5 minutes: only with a click');
});

test('a frame on another site is judged by the tab\'s page, not by its own address or what it reports', async () => {
  const w = worker([code('sms:1', {}, NOW - MIN)], { 9: 'https://evil.example/login' });
  await w.ready();
  const sender = { tab: { id: 9, url: 'https://evil.example/login' }, frameId: 3, url: 'https://login.contoso.test/frame' };
  const r = await w.send({ type: 'otp-field', hostname: 'login.contoso.test' }, sender);
  assert.equal(r.site, 'evil.example');
  assert.equal(r.codes[0].view.foreign, true);
  assert.equal(r.codes[0].view.autoFill, false);
  assert.equal(r.codes[0].view.display, '••••13');
});

test('codes pushed to waiting frames carry views for that tab', async () => {
  const w = worker([code('sms:1', {}, NOW - MIN)], { [TAB.id]: TAB.url, 9: 'https://fabrikam.test/' });
  await w.ready();
  await w.send({ type: 'otp-field', hostname: 'x' }, { tab: TAB, frameId: 0, documentId: 'doc-a' });
  await w.send({ type: 'otp-field', hostname: 'x' }, { tab: { id: 9, url: 'https://fabrikam.test/' }, frameId: 0, documentId: 'doc-b' });
  w.tabMessages.length = 0;
  w.ctx.broadcastCodes();
  for (let i = 0; i < 6; i++) await w.flush();
  const byTab = Object.fromEntries(w.tabMessages.filter((m) => m.msg.type === 'codes').map((m) => [m.tabId, m.msg]));
  assert.equal(byTab[TAB.id].site, 'contoso.test');
  assert.equal(byTab[TAB.id].codes[0].view.match, true);
  assert.equal(byTab[9].site, 'fabrikam.test');
  assert.equal(byTab[9].codes[0].view.foreign, true);
});

test('the popup gets the views for the active tab', async () => {
  const w = worker([code('sms:1', {}, NOW - MIN)]);
  await w.ready();
  const here = await w.send({ type: 'status', tabId: TAB.id }, {});
  assert.equal(here.codes[0].view.match, true);
  assert.deepEqual(here.codes[0].view.groups, ['482', '913']);
  const none = await w.send({ type: 'status' }, {});
  assert.equal(none.codes[0].view.match, false);
  assert.equal(none.site, null);
});

test('"Fill on this page": the frame gets the code only when it belongs to the tab\'s page', async () => {
  const w = worker([code('sms:1', {}, NOW - MIN), code('sms:used', { used: true }, NOW - MIN)], { [TAB.id]: TAB.url, 9: 'https://evil.example/' });
  await w.ready();
  assert.deepEqual(await w.send({ type: 'code-for-page', id: 'sms:1' }, { tab: TAB, frameId: 2 }), { ok: true, id: 'sms:1', code: '482913' });
  assert.deepEqual(await w.send({ type: 'code-for-page', id: 'sms:1' }, { tab: { id: 9, url: 'https://evil.example/' }, frameId: 0 }), { ok: false, reason: 'foreign' });
  assert.deepEqual(await w.send({ type: 'code-for-page', id: 'sms:1' }, {}), { ok: false, reason: 'foreign' }, 'not from a page');
  assert.deepEqual(await w.send({ type: 'code-for-page', id: 'sms:used' }, { tab: TAB, frameId: 0 }), { ok: false, reason: 'used' });
  assert.deepEqual(await w.send({ type: 'code-for-page', id: 'nope' }, { tab: TAB, frameId: 0 }), { ok: false, reason: 'unknown' });
});
