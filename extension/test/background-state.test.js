'use strict';

// Tests for the code state in background.js: codes are mirrored into chrome.storage.session, restored
// after a service-worker restart, purged after 10 minutes, and never written to storage.local or
// storage.sync. Also covers the OS notifications (cleared when used or expired, masked for spam or
// unverified codes). background.js runs in a vm context with a stubbed chrome API, no browser needed.

const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const { stubI18n } = require('./i18n-stub.js');

const EXT = path.join(__dirname, '..');
const MIN = 60_000;

/** A storage area stub that records every write */
function area(initial = {}) {
  const data = structuredClone(initial);
  const writes = [];
  return {
    data,
    writes,
    accessLevelCalls: 0,
    async get(keys) {
      if (keys == null) return structuredClone(data);
      const list = typeof keys === 'string' ? [keys] : Array.isArray(keys) ? keys : Object.keys(keys);
      const out = {};
      for (const k of list) if (k in data) out[k] = structuredClone(data[k]);
      return out;
    },
    async set(items) {
      writes.push(structuredClone(items));
      Object.assign(data, structuredClone(items));
    },
    async remove(keys) {
      for (const k of [].concat(keys)) delete data[k];
    },
    async setAccessLevel() {
      this.accessLevelCalls++;
    },
  };
}

const event = () => {
  const listeners = [];
  return { listeners, addListener: (fn) => listeners.push(fn), hasListeners: () => listeners.length > 0 };
};

/**
 * Start background.js like Chrome would start the service worker.
 * `session` is shared between starts to simulate a worker restart (storage.session outlives the worker).
 */
function startWorker({ session, local = area(), sync = area(), clock, tabs = {} }) {
  const notifications = { created: [], cleared: [] };
  const sockets = [];
  const onMessage = event();
  const onAlarm = event();

  class FakeWebSocket {
    constructor(url) {
      this.url = url;
      this.readyState = FakeWebSocket.CONNECTING;
      this.sent = [];
      sockets.push(this);
    }
    send(data) {
      this.sent.push(JSON.parse(data));
    }
    close() {
      this.readyState = FakeWebSocket.CLOSED;
    }
  }
  FakeWebSocket.CONNECTING = 0;
  FakeWebSocket.OPEN = 1;
  FakeWebSocket.CLOSED = 3;

  const chrome = {
    i18n: stubI18n('en'),
    storage: { session, local, sync, onChanged: event() },
    runtime: {
      getURL: (p) => path.join(EXT, p),
      onMessage,
      onStartup: event(),
      onInstalled: event(),
      openOptionsPage() {},
    },
    alarms: { create() {}, onAlarm },
    notifications: {
      create: (id, opts) => notifications.created.push({ id, ...opts }),
      clear: async (id) => notifications.cleared.push(id),
      onClicked: event(),
    },
    tabs: {
      get: async (id) => {
        if (!(id in tabs)) throw new Error('no tab');
        return { id, url: tabs[id] };
      },
      sendMessage: async () => {},
      onRemoved: event(),
    },
    action: { setBadgeText() {}, setBadgeBackgroundColor() {} },
    identity: { getRedirectURL: () => 'https://example.chromiumapp.org/' },
  };

  const ctx = {
    chrome,
    console: { log() {}, warn() {}, error() {} },
    WebSocket: FakeWebSocket,
    fetch: async (file) => ({ json: async () => JSON.parse(fs.readFileSync(file, 'utf8')) }),
    setInterval: () => 0,
    clearInterval() {},
    setTimeout: () => 0,
    clearTimeout() {},
    URL,
    URLSearchParams,
    TextEncoder,
    btoa,
    atob,
    crypto: globalThis.crypto,
    structuredClone,
  };
  ctx.self = ctx;
  vm.createContext(ctx);
  // Deterministic clock inside the worker
  vm.runInContext('Date.now = () => __clock.now;', Object.assign(ctx, { __clock: clock }));
  ctx.importScripts = (...files) => {
    for (const f of files) vm.runInContext(fs.readFileSync(path.join(EXT, f), 'utf8'), ctx, { filename: f });
  };
  vm.runInContext(fs.readFileSync(path.join(EXT, 'background.js'), 'utf8'), ctx, { filename: 'background.js' });

  // Answers come from another realm: turn them into plain objects of this one for deepEqual
  const send = (msg, sender = {}) =>
    new Promise((resolve) => {
      for (const fn of onMessage.listeners) fn(msg, sender, (r) => resolve(JSON.parse(JSON.stringify(r))));
    });
  const fire = (name) => onAlarm.listeners.forEach((fn) => fn({ name }));
  const ready = () => vm.runInContext('ready', ctx);
  const flush = () => new Promise((r) => setImmediate(r));
  return { ctx, send, fire, ready, flush, notifications, sockets, session, local, sync };
}

function code(id, over = {}, now) {
  return {
    id,
    code: '482913',
    source: 'sms',
    from: 'Contoso',
    serviceId: 'contoso',
    serviceName: 'Contoso',
    domains: ['contoso.test'],
    autoSubmit: true,
    receivedAt: now,
    expiresAt: now + 10 * MIN,
    used: false,
    ...over,
  };
}

/** No code-related data in storage.local or storage.sync */
function assertNoCodesOutsideSession(w) {
  for (const a of [w.local, w.sync]) {
    const dump = JSON.stringify({ writes: a.writes, data: a.data });
    assert.ok(!/482913|"codes"|contoso:/.test(dump), `code data leaked: ${dump}`);
  }
}

async function openSocket(w) {
  await w.flush();
  await w.flush();
  const ws = w.sockets[0];
  assert.ok(ws, 'companion socket was opened');
  ws.readyState = 1;
  ws.onopen && ws.onopen();
  return ws;
}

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
