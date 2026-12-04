#!/usr/bin/env node
// Minimal stand-in for the PC companion, used only by measure-startup.ps1 to measure the app's background cost
// while it is paired and connected. Answers GET /api/codes at once and holds GET /api/wait for 45 s (like the
// real long poll), always with no codes. Listens on 127.0.0.1 only; the emulator reaches it as 10.0.2.2.
//
//   node fake-companion.js <port> <token>
'use strict';
const http = require('http');

const port = Number(process.argv[2] || 47999);
const token = process.argv[3] || '';
const HOLD_MS = 45_000;
let requests = 0;

const server = http.createServer((req, res) => {
  requests++;
  const send = (status, body) => {
    res.writeHead(status, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify(body));
  };
  if (req.headers.authorization !== `Bearer ${token}`) return send(401, { error: 'unauthorized' });
  const url = new URL(req.url, 'http://x');
  if (url.pathname === '/api/codes') return send(200, { codes: [] });
  if (url.pathname === '/api/wait') {
    const t = setTimeout(() => send(200, { codes: [], events: [], now: Date.now() }), HOLD_MS);
    req.on('close', () => clearTimeout(t));
    return undefined;
  }
  return send(404, { error: 'not_found' });
});

server.listen(port, '127.0.0.1', () => console.log(`fake companion on 127.0.0.1:${port}`));
process.on('SIGTERM', () => {
  console.log(`requests=${requests}`);
  process.exit(0);
});
