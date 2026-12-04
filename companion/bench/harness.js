'use strict';

// Child process of bench.js: runs the companion's HTTP/WebSocket server on an ephemeral loopback port with an
// in-memory store, and answers memory and ingest requests over IPC. Usage: node --expose-gc harness.js <root>

const path = require('node:path');
const { once } = require('node:events');

const root = path.resolve(process.argv[2] || path.join(__dirname, '..'));
const src = (m) => require(path.join(root, 'src', m));
const { startServer } = src('server');
const { CodeStore } = src('store');
const { ingest } = src('ingest');

const quiet = { info() {}, warn() {}, error() {} };
const tokens = { extension: 'bench-ext-0123456789abcdef', phone: 'bench-phone-0123456789abcdef' };

function mem() {
  if (global.gc) global.gc();
  const m = process.memoryUsage();
  return { rss: m.rss, heapUsed: m.heapUsed, heapTotal: m.heapTotal, external: m.external };
}

async function main() {
  const store = new CodeStore();
  store.setMaxListeners(1000);
  // The SMS rate limit (30 per minute and token) would stop the latency run; a clock that jumps 2.1 s per
  // request keeps every request inside the limit without touching the limiter itself.
  let fake = Date.now();
  const now = () => (fake += 2100);
  const cfg = { host: '127.0.0.1', port: 0, tokens };
  const { server } = startServer({ cfg, store, onNudge() {}, status: () => ({ sources: [], codes: 0 }), log: quiet, now });
  if (!server.listening) await once(server, 'listening');

  process.on('message', (m) => {
    if (m.cmd === 'mem') process.send({ id: m.id, mem: mem(), listeners: store.listenerCount('code') + store.listenerCount('used') });
    else if (m.cmd === 'ingest') {
      const t0 = performance.now();
      for (const msg of m.messages) ingest(store, msg, quiet);
      process.send({ id: m.id, ms: performance.now() - t0, codes: store.codes.size, mem: mem() });
    } else if (m.cmd === 'exit') process.exit(0);
  });
  process.send({ ready: true, port: server.address().port, tokens, mem: mem() });
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
