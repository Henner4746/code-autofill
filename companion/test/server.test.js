'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const http = require('node:http');
const { once } = require('node:events');
const WebSocket = require('ws');
const { startServer } = require('../src/server');
const { CodeStore } = require('../src/store');

const quiet = { info() {}, warn() {}, error() {} };
const TOKENS = { extension: 'ext-token-0123456789abcdef', phone: 'phone-token-0123456789abcdef' };

async function start(tokens = TOKENS) {
  const store = new CodeStore();
  const cfg = { host: '127.0.0.1', port: 0, tokens };
  const { server, wss } = startServer({ cfg, store, onNudge() {}, status: () => ({ sources: [], codes: 0 }), log: quiet });
  await once(server, 'listening');
  const port = server.address().port;
  const stop = async () => {
    for (const ws of wss.clients) ws.terminate();
    wss.close();
    server.closeAllConnections?.();
    await new Promise((r) => server.close(r));
  };
  return { port, store, stop };
}

function request(port, { method = 'GET', path = '/api/codes', headers = {}, body } = {}) {
  return new Promise((resolve, reject) => {
    const req = http.request({ host: '127.0.0.1', port, method, path, headers }, (res) => {
      let data = '';
      res.on('data', (c) => (data += c));
      res.on('end', () => resolve({ status: res.statusCode, body: data ? JSON.parse(data) : null }));
    });
    req.on('error', reject);
    if (body) req.write(body);
    req.end();
  });
}
const bearer = (t) => ({ authorization: `Bearer ${t}` });

test('server', async (t) => {
  const srv = await start();
  t.after(srv.stop);

  await t.test('listens on an ephemeral port', () => {
    assert.ok(srv.port > 0 && srv.port !== 47823);
  });

  await t.test('health needs no token', async () => {
    assert.equal((await request(srv.port, { path: '/health' })).status, 200);
  });

  await t.test('missing token -> 401', async () => {
    assert.equal((await request(srv.port)).status, 401);
  });

  await t.test('wrong token -> 401', async () => {
    assert.equal((await request(srv.port, { headers: bearer('nope') })).status, 401);
    assert.equal((await request(srv.port, { headers: bearer(TOKENS.extension + 'x') })).status, 401);
    assert.equal((await request(srv.port, { path: '/api/codes?token=nope' })).status, 401);
  });

  await t.test('extension token from loopback without Origin is accepted', async () => {
    const r = await request(srv.port, { headers: bearer(TOKENS.extension) });
    assert.equal(r.status, 200);
    assert.deepEqual(r.body, { codes: [] });
  });

  await t.test('extension token with chrome-extension:// Origin is accepted', async () => {
    const r = await request(srv.port, { headers: { ...bearer(TOKENS.extension), origin: 'chrome-extension://abcdefghijklmnopabcdefghijklmnop' } });
    assert.equal(r.status, 200);
  });

  await t.test('phone token with a loopback Origin is accepted', async () => {
    const r = await request(srv.port, { headers: { ...bearer(TOKENS.phone), origin: 'http://localhost:5173' } });
    assert.equal(r.status, 200);
  });

  await t.test('foreign Origin is rejected even with a valid token', async () => {
    for (const origin of ['https://evil.example', 'http://localhost.evil.example', 'http://127.0.0.1.evil.example:47823', 'null']) {
      for (const token of [TOKENS.extension, TOKENS.phone]) {
        const r = await request(srv.port, { headers: { ...bearer(token), origin } });
        assert.equal(r.status, 403, `${origin} was accepted`);
      }
    }
  });

  await t.test('extension token from a web page on this PC is rejected', async () => {
    const r = await request(srv.port, { headers: { ...bearer(TOKENS.extension), origin: 'http://localhost:8080' } });
    assert.equal(r.status, 401);
  });

  await t.test('phone token can post an SMS, extension token cannot', async () => {
    const body = JSON.stringify({ from: 'Microsoft', text: 'Ihr Microsoft-Sicherheitscode lautet 8312' });
    const headers = { 'content-type': 'application/json' };
    assert.equal((await request(srv.port, { method: 'POST', path: '/api/sms', headers: { ...headers, ...bearer(TOKENS.extension) }, body })).status, 403);
    const r = await request(srv.port, { method: 'POST', path: '/api/sms', headers: { ...headers, ...bearer(TOKENS.phone) }, body });
    assert.equal(r.status, 200);
    assert.equal(r.body.code.code, '8312');
  });

  await t.test('websocket: foreign Origin and wrong token are rejected, extension is accepted', async () => {
    const connect = (token, origin) =>
      new Promise((resolve) => {
        const ws = new WebSocket(`ws://127.0.0.1:${srv.port}/ws?token=${encodeURIComponent(token)}`, origin ? { origin } : {});
        ws.on('unexpected-response', (_req, res) => resolve(res.statusCode));
        ws.on('error', () => resolve('error'));
        ws.on('message', (data) => {
          const msg = JSON.parse(String(data));
          ws.close();
          resolve(msg.type);
        });
      });
    assert.equal(await connect(TOKENS.extension, 'https://evil.example'), 403);
    assert.equal(await connect('nope', 'chrome-extension://abcdefghijklmnopabcdefghijklmnop'), 401);
    assert.equal(await connect(TOKENS.extension, 'chrome-extension://abcdefghijklmnopabcdefghijklmnop'), 'hello');
    assert.equal(await connect(TOKENS.phone), 'hello');
  });
});

test('an empty configured token never matches a missing token', async (t) => {
  const srv = await start({ extension: '', phone: '' });
  t.after(srv.stop);
  assert.equal((await request(srv.port)).status, 401);
  assert.equal((await request(srv.port, { headers: { 'x-token': '' } })).status, 401);
});
