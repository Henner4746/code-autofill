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

async function start(tokens = TOKENS, extra = {}) {
  const store = new CodeStore();
  const cfg = { host: '127.0.0.1', port: 0, tokens, ...extra };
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
const EXT_ORIGIN = 'chrome-extension://abcdefghijklmnopabcdefghijklmnop';
const entry = (over = {}) => ({ code: '482913', source: 'sms', from: 'Microsoft', domains: ['live.com'], confidence: 1, ...over });

/** Opens a WebSocket and records every message; resolves once `hello` arrived. */
function wsClient(port, token, origin) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(`ws://127.0.0.1:${port}/ws?token=${encodeURIComponent(token)}`, origin ? { origin } : {});
    const messages = [];
    const waiters = [];
    ws.on('message', (data) => {
      const msg = JSON.parse(String(data));
      messages.push(msg);
      for (const w of [...waiters]) if (w.match(msg)) waiters.splice(waiters.indexOf(w), 1) && w.resolve(msg);
      if (msg.type === 'hello') resolve(client);
    });
    ws.on('error', reject);
    const client = {
      ws,
      messages,
      next: (match) =>
        new Promise((res, rej) => {
          const hit = messages.find(match);
          if (hit) return res(hit);
          const timer = setTimeout(() => rej(new Error('websocket message timeout')), 3000);
          waiters.push({ match, resolve: (m) => (clearTimeout(timer), res(m)) });
        }),
    };
  });
}
const delay = (ms) => new Promise((r) => setTimeout(r, ms));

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

test('every error is { error: snake_case code, message: English text } with the same HTTP status as before', async (t) => {
  const srv = await start(TOKENS, { smsHmacSecret: 'hmac-secret-0123456789' });
  t.after(srv.stop);
  const json = { 'content-type': 'application/json' };
  const cases = [
    [{}, 401, 'unauthorized'],
    [{ headers: { ...bearer(TOKENS.phone), origin: 'https://evil.example' } }, 403, 'origin_not_allowed'],
    [{ path: '/api/status', headers: bearer(TOKENS.phone) }, 403, 'extension_only'],
    [{ method: 'POST', path: '/api/sms', headers: { ...json, ...bearer(TOKENS.extension) }, body: '{"text":"Code 1234"}' }, 403, 'phone_only'],
    [{ method: 'POST', path: '/api/sms', headers: { ...json, ...bearer(TOKENS.phone) }, body: '{"text":"Code 1234"}' }, 401, 'invalid_signature'],
    [{ method: 'POST', path: '/api/sms', headers: { ...json, ...bearer(TOKENS.phone), 'x-signature': 'ab' }, body: '{"text":"Code 1234"}' }, 401, 'invalid_signature'],
    [{ path: '/api/nope', headers: bearer(TOKENS.phone) }, 404, 'not_found'],
    [{ method: 'DELETE', path: '/api/codes', headers: bearer(TOKENS.phone) }, 404, 'not_found'],
    [{ method: 'POST', path: '/api/codes/does-not-exist/used', headers: bearer(TOKENS.phone) }, 404, 'code_not_found'],
  ];
  for (const [opts, status, error] of cases) {
    const r = await request(srv.port, opts);
    assert.equal(r.status, status, `${error}: status`);
    assert.equal(r.body.error, error);
    assert.match(r.body.error, /^[a-z]+(_[a-z]+)*$/);
    assert.equal(typeof r.body.message, 'string');
    assert.match(r.body.message, /^[\x20-\x7e]+$/, `${error}: message is plain English ASCII`);
    assert.deepEqual(Object.keys(r.body).sort(), ['error', 'message']);
  }
});

test('a signed SMS without text is missing_text (400)', async (t) => {
  const secret = 'hmac-secret-0123456789';
  const srv = await start(TOKENS, { smsHmacSecret: secret });
  t.after(srv.stop);
  const body = '{"from":"Microsoft"}';
  const sig = require('node:crypto').createHmac('sha256', secret).update(body).digest('hex');
  const r = await request(srv.port, { method: 'POST', path: '/api/sms', headers: { 'content-type': 'application/json', 'x-signature': sig, ...bearer(TOKENS.phone) }, body });
  assert.equal(r.status, 400);
  assert.deepEqual(r.body, { error: 'missing_text', message: 'The SMS has no message text.' });
});

test('POST /api/codes/:id/used', async (t) => {
  const srv = await start();
  t.after(srv.stop);
  const used = (id, headers = bearer(TOKENS.phone)) => request(srv.port, { method: 'POST', path: `/api/codes/${encodeURIComponent(id)}/used`, headers });

  await t.test('needs a token', async () => {
    const item = srv.store.add(entry({ dedupeKey: 'auth' }));
    const r = await used(item.id, {});
    assert.equal(r.status, 401);
    assert.equal(r.body.error, 'unauthorized');
    assert.equal(item.used, false);
  });

  await t.test('unknown ids are 404 code_not_found', async () => {
    for (const id of ['nope', '00000000-0000-4000-8000-000000000000', '%E0%A4%A']) {
      const r = await request(srv.port, { method: 'POST', path: `/api/codes/${id}/used`, headers: bearer(TOKENS.phone) });
      assert.equal(r.status, 404, id);
    }
  });

  await t.test('marks the code used, broadcasts once and is idempotent', async () => {
    const ext = await wsClient(srv.port, TOKENS.extension, EXT_ORIGIN);
    const phone = await wsClient(srv.port, TOKENS.phone);
    t.after(() => (ext.ws.close(), phone.ws.close()));
    const item = srv.store.add(entry({ dedupeKey: 'idem' }));
    await ext.next((m) => m.type === 'code' && m.code.id === item.id);

    const first = await used(item.id, bearer(TOKENS.extension));
    assert.equal(first.status, 200);
    assert.equal(first.body.ok, true);
    assert.equal(first.body.code.id, item.id);
    assert.equal(first.body.code.used, true);
    assert.deepEqual(await ext.next((m) => m.type === 'used'), { type: 'used', id: item.id });
    assert.deepEqual(await phone.next((m) => m.type === 'used'), { type: 'used', id: item.id });

    const again = await used(item.id);
    assert.equal(again.status, 200);
    assert.equal(again.body.code.used, true);
    await delay(100);
    assert.equal(ext.messages.filter((m) => m.type === 'used').length, 1, 'no second broadcast');
    assert.equal(phone.messages.filter((m) => m.type === 'used').length, 1, 'no second broadcast');
  });

  await t.test('GET /api/codes and the hello message include used', async () => {
    const r = await request(srv.port, { headers: bearer(TOKENS.phone) });
    assert.equal(r.status, 200);
    assert.ok(r.body.codes.length >= 2);
    for (const c of r.body.codes) assert.equal(typeof c.used, 'boolean');
    assert.ok(r.body.codes.some((c) => c.used === true));
    assert.ok(r.body.codes.some((c) => c.used === false));
    const ws = await wsClient(srv.port, TOKENS.phone);
    ws.ws.close();
    const hello = ws.messages[0];
    for (const c of hello.codes) assert.equal(typeof c.used, 'boolean');
  });
});

test('long-poll /api/wait delivers used events', async (t) => {
  const srv = await start();
  t.after(srv.stop);
  const wait = (since) => request(srv.port, { path: `/api/wait?since=${since}`, headers: bearer(TOKENS.phone) });

  const item = srv.store.add(entry({ dedupeKey: 'lp' }));
  const r1 = await wait(0);
  assert.equal(r1.body.codes[0].id, item.id);
  assert.deepEqual(r1.body.events, []);

  // A pending poll is answered as soon as another device marks the code used
  const pending = wait(r1.body.now);
  await delay(100);
  srv.store.markUsed(item.id);
  const r2 = await pending;
  assert.equal(r2.status, 200);
  assert.deepEqual(r2.body.codes, []);
  assert.deepEqual(r2.body.events, [{ type: 'used', id: item.id }]);

  // An event that happened before the poll is delivered immediately, and only once
  const r3 = await wait(r1.body.now);
  assert.deepEqual(r3.body.events, [{ type: 'used', id: item.id }]);
  const pending2 = wait(r2.body.now);
  await delay(100);
  const next = srv.store.add(entry({ code: '777888', dedupeKey: 'lp2' }));
  const r4 = await pending2;
  assert.deepEqual(r4.body.events, []);
  assert.deepEqual(r4.body.codes.map((c) => c.id), [next.id]);
});

test('old clients that know nothing about used keep working', async (t) => {
  const srv = await start();
  t.after(srv.stop);

  // Legacy WebSocket client: understands only hello and code, like extension 1.1
  const legacyCodes = [];
  const legacy = await wsClient(srv.port, TOKENS.extension, EXT_ORIGIN);
  t.after(() => legacy.ws.close());
  legacy.ws.on('message', (data) => {
    const msg = JSON.parse(String(data));
    if (msg.type === 'code') legacyCodes.push(msg.code.code);
  });

  // Legacy long-poll client: reads only `codes` and `now`, like Android app 1.1 (Api.waitCodes)
  let since = 0;
  const legacyPoll = async () => {
    const r = await request(srv.port, { path: `/api/wait?since=${since}`, headers: bearer(TOKENS.phone) });
    assert.equal(r.status, 200);
    since = r.body.now ?? Date.now();
    return (r.body.codes || []).map((c) => c.code);
  };

  const a = srv.store.add(entry({ code: '111222', dedupeKey: 'old-a' }));
  assert.deepEqual(await legacyPoll(), ['111222']);

  // Another device marks it used: the legacy poll just gets an empty list and polls again
  const pending = legacyPoll();
  await delay(100);
  const r = await request(srv.port, { method: 'POST', path: `/api/codes/${a.id}/used`, headers: bearer(TOKENS.phone) });
  assert.equal(r.status, 200);
  assert.deepEqual(await pending, []);

  // ... and still receives the next code
  const pending2 = legacyPoll();
  await delay(100);
  srv.store.add(entry({ code: '333444', dedupeKey: 'old-b' }));
  assert.deepEqual(await pending2, ['333444']);
  await legacy.next((m) => m.type === 'code' && m.code.code === '333444');
  assert.deepEqual(legacyCodes, ['111222', '333444']);

  // The legacy endpoint and the legacy WebSocket message still work
  assert.deepEqual((await request(srv.port, { method: 'POST', path: '/api/used', headers: bearer(TOKENS.phone), body: '{"id":"unknown"}' })).body, { ok: true });
  const c = srv.store.add(entry({ code: '555666', dedupeKey: 'old-c' }));
  legacy.ws.send(JSON.stringify({ type: 'used', id: c.id }));
  assert.deepEqual(await legacy.next((m) => m.type === 'used' && m.id === c.id), { type: 'used', id: c.id });
  assert.equal(c.used, true);
});
