'use strict';

// Test harness for background.js: runs the service worker in a vm context with a stubbed chrome API
// (storage areas that record writes, notifications, tabs, a fake WebSocket and an optional fetch stub).
// Shared by background-state.test.js and used-sync.test.js. Not a test file itself.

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
  return {
    listeners,
    addListener: (fn) => listeners.includes(fn) || listeners.push(fn),
    removeListener: (fn) => listeners.includes(fn) && listeners.splice(listeners.indexOf(fn), 1),
    hasListeners: () => listeners.length > 0,
  };
};

/**
 * Start background.js like Chrome would start the service worker.
 * `session` is shared between starts to simulate a worker restart (storage.session outlives the worker), and
 * so can `alarms` (name -> alarm info, as chrome.alarms keeps them).
 * `documents`: documentIds that still exist; a message sent to any other documentId fails like in Chrome
 * ("Receiving end does not exist"). Without it, every document exists.
 */
function startWorker({ session = area(), local = area(), sync = area(), alarms = new Map(), clock, tabs = {}, documents, fetch: fetchStub }) {
  const notifications = { created: [], cleared: [] };
  const sockets = [];
  const tabMessages = []; // { tabId, msg, frameId } sent to content scripts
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
    alarms: {
      create: async (name, info) => void alarms.set(name, { name, ...info }),
      get: async (name) => alarms.get(name),
      clear: async (name) => alarms.delete(name),
      onAlarm,
    },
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
      sendMessage: async (tabId, msg, opts) => {
        tabMessages.push({ tabId, msg: JSON.parse(JSON.stringify(msg)), frameId: opts && opts.frameId, documentId: opts && opts.documentId });
        if (opts && opts.documentId && documents && !documents.has(opts.documentId)) {
          throw new Error('Could not establish connection. Receiving end does not exist.');
        }
      },
      onRemoved: event(),
      onUpdated: event(),
    },
    action: { setBadgeText() {}, setBadgeBackgroundColor() {} },
    identity: { getRedirectURL: () => 'https://example.chromiumapp.org/' },
  };

  const ctx = {
    chrome,
    console: { log() {}, warn() {}, error() {} },
    WebSocket: FakeWebSocket,
    // Extension files (the WebAssembly module) are read from disk; anything else goes to the test's fetch stub
    fetch: async (url, opts) => {
      if (!/^https?:/.test(String(url))) return new Response(fs.readFileSync(url), { headers: { 'content-type': 'application/wasm' } });
      if (!fetchStub) throw new TypeError('fetch failed (no stub)');
      return fetchStub(String(url), opts);
    },
    setInterval: () => 0,
    clearInterval() {},
    setTimeout: () => 0,
    clearTimeout() {},
    URL,
    URLSearchParams,
    TextEncoder,
    TextDecoder,
    Response,
    performance,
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
  return { ctx, send, fire, ready, flush, notifications, sockets, tabMessages, session, local, sync, alarms };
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

module.exports = { EXT, MIN, area, event, startWorker, code, assertNoCodesOutsideSession, openSocket };
