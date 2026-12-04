#!/usr/bin/env node
// Minimal stand-in for the PC companion, used by measure-startup.ps1 to measure the app's background cost while it
// is paired and connected, and for end-to-end checks on the emulator. Answers GET /api/codes at once and holds
// GET /api/wait for 45 s (like the real long poll). Listens on 127.0.0.1 only; the emulator reaches it as 10.0.2.2.
//
//   node fake-companion.js <port> <token>
//
// Without test requests it never has codes. For end-to-end checks (same token required):
//   POST /test/code   {"code":"135790","serviceId":"github","serviceName":"GitHub",...}  adds a code and answers
//                     every waiting long poll with it; fields default to an ordinary trusted SMS code
//   POST /test/used   {"id":"..."}  marks a code used and sends the "used" event, as if another device used it
//   GET  /test/state  what the app sent: forwarded SMS (sender and length only) and ids it reported as used
'use strict';
const http = require('http');
const crypto = require('crypto');

const port = Number(process.argv[2] || 47999);
const token = process.argv[3] || '';
const HOLD_MS = 45_000;
let requests = 0;

const codes = [];
const events = [];
const sms = [];
const reported = [];
const waiting = new Set();

function readBody(req) {
  return new Promise((resolve) => {
    let data = '';
    req.on('data', (c) => (data += c));
    req.on('end', () => resolve(data));
  });
}

// Answers every waiting long poll with what reached the companion since its `after`
function release() {
  for (const w of waiting) w();
}

function answer(after, now) {
  return {
    codes: codes.filter((c) => c.addedAt >= after && !c.used).map(({ addedAt, ...c }) => c),
    events: events.filter((e) => e.at >= after).map(({ at, ...e }) => e),
    now,
  };
}

const server = http.createServer(async (req, res) => {
  requests++;
  const send = (status, body) => {
    res.writeHead(status, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify(body));
  };
  if (req.headers.authorization !== `Bearer ${token}`) return send(401, { error: 'unauthorized', message: 'bad token' });
  const url = new URL(req.url, 'http://x');
  const now = Date.now();
  if (req.method === 'GET' && url.pathname === '/api/codes') {
    return send(200, { codes: codes.map(({ addedAt, ...c }) => c) });
  }
  if (req.method === 'GET' && url.pathname === '/api/wait') {
    const after = Number(url.searchParams.get('after') || 0);
    const ready = answer(after, now);
    if (ready.codes.length || ready.events.length) return send(200, ready);
    const done = () => {
      clearTimeout(t);
      waiting.delete(done);
      send(200, answer(after, Date.now()));
    };
    const t = setTimeout(done, HOLD_MS);
    waiting.add(done);
    req.on('close', () => {
      clearTimeout(t);
      waiting.delete(done);
    });
    return undefined;
  }
  if (req.method === 'POST' && url.pathname === '/api/sms') {
    const body = JSON.parse((await readBody(req)) || '{}');
    // Only the sender and the length are kept, never the text
    sms.push({ from: body.from, length: String(body.text || '').length, receivedStamp: body.receivedStamp });
    return send(200, { code: null });
  }
  const used = url.pathname.match(/^\/api\/codes\/([^/]+)\/used$/);
  if (req.method === 'POST' && used) {
    const id = decodeURIComponent(used[1]);
    const c = codes.find((x) => x.id === id);
    if (!c) return send(404, { error: 'code_not_found', message: 'unknown code' });
    reported.push(id);
    if (!c.used) {
      c.used = true;
      events.push({ type: 'used', id, at: now });
      release();
    }
    return send(200, { ok: true });
  }
  if (req.method === 'POST' && url.pathname === '/test/code') {
    const body = JSON.parse((await readBody(req)) || '{}');
    const c = {
      id: crypto.randomUUID(),
      code: '135790',
      source: 'sms',
      from: 'GitHub',
      serviceId: 'github',
      serviceName: 'GitHub',
      domains: ['github.com'],
      autoSubmit: true,
      finance: false,
      receivedAt: now,
      expiresAt: now + 600_000,
      used: false,
      ...body,
      addedAt: now,
    };
    codes.push(c);
    release();
    return send(200, { id: c.id });
  }
  if (req.method === 'POST' && url.pathname === '/test/used') {
    const { id } = JSON.parse((await readBody(req)) || '{}');
    const c = codes.find((x) => x.id === id);
    if (!c) return send(404, { error: 'code_not_found' });
    c.used = true;
    events.push({ type: 'used', id, at: now });
    release();
    return send(200, { ok: true });
  }
  if (req.method === 'GET' && url.pathname === '/test/state') {
    return send(200, { requests, sms, reported });
  }
  return send(404, { error: 'not_found' });
});

server.listen(port, '127.0.0.1', () => console.log(`fake companion on 127.0.0.1:${port}`));
process.on('SIGTERM', () => {
  console.log(`requests=${requests}`);
  process.exit(0);
});
