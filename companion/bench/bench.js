'use strict';

// Reproducible performance benchmark of the companion. No dependency beyond the companion's own.
//
//   npm run bench                       full run (idle CPU over 60 s)
//   npm run bench -- --quick            short run (idle CPU over 5 s, fewer repetitions)
//   npm run bench -- --json out.json    also write the results as JSON
//   npm run bench -- --root <dir>       benchmark another checkout of companion/ (needs its node_modules)
//   npm run bench -- --install          also time "npm ci" in a temporary directory (uses the npm cache)
//   npm run bench -- --only gmail,throughput   run only these sections (require, startup, memory, throughput,
//                                       gmail, outlook, latency, modules, idle)
//
// Nothing here touches the user's configuration: the real companion is started with CODE_AUTOFILL_HOME set to
// a temporary directory, on an ephemeral port bound to 127.0.0.1, without Gmail or Outlook. The Gmail section runs
// src/sources/gmail.js against a fake IMAP server in a child process (bench/gmail.js), the Outlook section runs
// src/sources/outlook.js against a fake Microsoft Graph (bench/outlook.js); nothing goes to the network.

const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const http = require('node:http');
const { spawn, spawnSync, execFileSync } = require('node:child_process');
const corpus = require('./corpus');

const args = process.argv.slice(2);
const flag = (name) => args.includes(name);
const option = (name, def) => {
  const i = args.indexOf(name);
  return i >= 0 && args[i + 1] ? args[i + 1] : def;
};
const QUICK = flag('--quick');
const ROOT = path.resolve(option('--root', path.join(__dirname, '..')));
const IDLE_S = Number(option('--idle', QUICK ? 5 : 60));
const REPS = QUICK ? 3 : 7;
const GMAIL_N = QUICK ? 5 : 50;
const OUTLOOK_N = QUICK ? 5 : 20;
const ONLY = option('--only', '').split(',').filter(Boolean);
const LAT_N = QUICK ? 50 : 200;
const results = { root: ROOT, node: process.version, platform: `${process.platform}-${process.arch}`, date: new Date().toISOString() };

const median = (a) => {
  const s = [...a].sort((x, y) => x - y);
  return s.length ? s[Math.floor((s.length - 1) / 2)] : NaN;
};
const pct = (a, p) => {
  const s = [...a].sort((x, y) => x - y);
  return s[Math.min(s.length - 1, Math.ceil((p / 100) * s.length) - 1)];
};
const mb = (b) => (b / 1024 / 1024).toFixed(1);
const ms = (v) => (v < 10 ? v.toFixed(2) : v.toFixed(1));
const section = (title) => console.log(`\n== ${title}`);
const row = (label, value) => console.log(`  ${label.padEnd(44)} ${value}`);

function tempHome() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'codehop-bench-'));
  fs.writeFileSync(path.join(dir, 'config.json'), JSON.stringify({ port: 0, host: '127.0.0.1' }));
  return dir;
}

// ---------------------------------------------------------------------------------------------- require times
function requireTimes() {
  section(`require() time per module, fresh process each, median of ${REPS}`);
  const own = (m) => path.join(ROOT, 'src', m);
  const mods = [
    ...['config', 'i18n', 'extract', 'services', 'mailauth', 'store', 'ingest', 'server', 'secrets', 'sources/gmail', 'sources/outlook'].map((m) => [`src/${m}`, [own(m)]]),
    // everything src/index.js requires at the top, without running main()
    ['src/index.js imports', ['config', 'secrets', 'store', 'server', 'ingest', 'i18n'].map(own)],
    ...['ws', 'tldts', 'imapflow', 'mailparser', 'html-to-text', '@azure/msal-node', '@azure/msal-node-extensions'].map((m) => [m, [m]]),
  ];
  const out = {};
  for (const [m, targets] of mods) {
    const code = `const t=performance.now();for(const p of ${JSON.stringify(targets)})require(p);process.stdout.write(JSON.stringify([performance.now()-t,Object.keys(require.cache).length]))`;
    const times = [];
    let count = 0;
    for (let i = 0; i < REPS; i++) {
      const r = spawnSync(process.execPath, ['-e', code], { cwd: ROOT, encoding: 'utf8', env: { ...process.env, CODE_AUTOFILL_HOME: os.tmpdir() } });
      if (r.status !== 0) throw new Error(`require ${m} failed: ${r.stderr}`);
      const [t, n] = JSON.parse(r.stdout);
      times.push(t);
      count = n;
    }
    out[m] = { ms: median(times), files: count };
    row(m, `${ms(out[m].ms).padStart(7)} ms  (${count} files)`);
  }
  results.require = out;
}

// ------------------------------------------------------------------------------- real companion: start + idle
function startCompanion(home) {
  const t0 = performance.now();
  const child = spawn(process.execPath, ['--expose-gc', '--require', path.join(__dirname, 'probe.js'), path.join(ROOT, 'src', 'index.js')], {
    cwd: ROOT,
    env: { ...process.env, CODE_AUTOFILL_HOME: home, CODEHOP_LANG: 'en' },
    stdio: ['ignore', 'pipe', 'pipe', 'ipc'],
  });
  let out = '';
  let err = '';
  child.stderr.on('data', (d) => (err += d));
  const listening = new Promise((resolve, reject) => {
    child.stdout.on('data', (d) => {
      out += d;
      const m = /http:\/\/[^\s]+:(\d+)/.exec(out);
      if (m) resolve({ wall: performance.now() - t0, port: Number(m[1]) });
    });
    child.on('exit', (code) => reject(new Error(`companion exited (${code}): ${err || out}`)));
  });
  let seq = 0;
  const query = (extra = {}) =>
    new Promise((resolve) => {
      const id = ++seq;
      const on = (m) => {
        if (m && m.probe && m.id === id) {
          child.off('message', on);
          resolve(m);
        }
      };
      child.on('message', on);
      child.send({ probe: true, id, ...extra });
    });
  const stop = () =>
    new Promise((resolve) => {
      child.once('exit', resolve);
      child.kill();
    });
  return { child, listening, query, stop };
}

async function startup() {
  section(`Start-up of src/index.js (no mail sources), median of ${REPS}`);
  const wall = [];
  const inProc = [];
  const rss = [];
  const heap = [];
  let modules = 0;
  for (let i = 0; i < REPS; i++) {
    const home = tempHome();
    const c = startCompanion(home);
    const { wall: w } = await c.listening;
    const p = await c.query();
    const g = await c.query({ gc: true });
    wall.push(w);
    inProc.push(p.listeningAt);
    rss.push(p.mem.rss);
    heap.push(g.mem.heapUsed);
    modules = p.modules;
    await c.stop();
    fs.rmSync(home, { recursive: true, force: true });
  }
  results.startup = { wallMs: median(wall), inProcessMs: median(inProc), rss: median(rss), heapUsedAfterGc: median(heap), modules };
  row('spawn -> "listening" line (wall)', `${ms(median(wall))} ms`);
  row('process start -> listening (in process)', `${ms(median(inProc))} ms`);
  row('RSS after start', `${mb(median(rss))} MB`);
  row('heap used after start (after GC)', `${mb(median(heap))} MB`);
  row('modules loaded', String(modules));
}

async function idle() {
  section(`Idle CPU of src/index.js over ${IDLE_S} s (no mail sources, no clients)`);
  const home = tempHome();
  const c = startCompanion(home);
  await c.listening;
  await new Promise((r) => setTimeout(r, 1000)); // let start-up work settle
  const a = await c.query();
  await new Promise((r) => setTimeout(r, IDLE_S * 1000));
  const b = await c.query();
  await c.stop();
  fs.rmSync(home, { recursive: true, force: true });
  const cpuMs = (b.cpu.user + b.cpu.system - a.cpu.user - a.cpu.system) / 1000;
  results.idle = { seconds: IDLE_S, cpuMs, cpuMsPerMinute: (cpuMs / IDLE_S) * 60, resources: b.resources };
  row('CPU time used', `${ms(cpuMs)} ms (${ms((cpuMs / IDLE_S) * 60)} ms per minute)`);
  row('active resources', b.resources.join(', '));
}

// ------------------------------------------------------------------------------------------ harness (server)
function startHarness() {
  const child = spawn(process.execPath, ['--expose-gc', path.join(__dirname, 'harness.js'), ROOT], { cwd: ROOT, stdio: ['ignore', 'inherit', 'inherit', 'ipc'] });
  let seq = 0;
  const ready = new Promise((resolve, reject) => {
    child.once('message', resolve);
    child.once('exit', (code) => reject(new Error(`harness exited (${code})`)));
  });
  const call = (msg) =>
    new Promise((resolve) => {
      const id = ++seq;
      const on = (m) => {
        if (m.id === id) {
          child.off('message', on);
          resolve(m);
        }
      };
      child.on('message', on);
      child.send({ id, ...msg });
    });
  const stop = () =>
    new Promise((resolve) => {
      child.once('exit', resolve);
      child.send({ cmd: 'exit' });
    });
  return { ready, call, stop };
}

async function memory() {
  section('Memory of the server + store (harness, after GC)');
  const h = startHarness();
  const { mem: m0 } = await h.ready;
  const sms = corpus.smsCases(ROOT);
  const messages = [];
  for (let i = 0; i < 1000; i++) {
    const s = sms[i % sms.length];
    messages.push({ ...s, id: `bench-${i}`, receivedAt: Date.now() });
  }
  const r = await h.call({ cmd: 'ingest', messages });
  await h.stop();
  results.memory = { start: m0, after1000: r.mem, codesKept: r.codes };
  row('RSS / heap after start', `${mb(m0.rss)} MB / ${mb(m0.heapUsed)} MB`);
  row('RSS / heap after 1,000 ingested SMS', `${mb(r.mem.rss)} MB / ${mb(r.mem.heapUsed)} MB (${r.codes} codes kept)`);
}

function request(port, { method = 'GET', path: p, headers = {}, body, agent }) {
  return new Promise((resolve, reject) => {
    const req = http.request({ host: '127.0.0.1', port, method, path: p, headers, agent }, (res) => {
      let data = '';
      res.on('data', (c) => (data += c));
      res.on('end', () => resolve({ status: res.statusCode, body: data ? JSON.parse(data) : null }));
    });
    req.on('error', reject);
    if (body) req.write(body);
    req.end();
  });
}

async function latency() {
  section(`Latency POST /api/sms -> delivery, ${LAT_N} requests each`);
  const WebSocket = require(require.resolve('ws', { paths: [ROOT] }));
  const h = startHarness();
  const { port, tokens } = await h.ready;
  const auth = { authorization: `Bearer ${tokens.phone}`, 'content-type': 'application/json' };
  const agent = new http.Agent({ keepAlive: true, maxSockets: 4 });
  const ws = new WebSocket(`ws://127.0.0.1:${port}/ws?token=${tokens.phone}`);
  const waiters = new Map();
  await new Promise((resolve, reject) => {
    ws.on('message', (d) => {
      const m = JSON.parse(String(d));
      if (m.type === 'hello') resolve();
      if (m.type === 'code' && waiters.has(m.code.code)) waiters.get(m.code.code)(performance.now());
    });
    ws.on('error', reject);
  });
  const sms = (i) => {
    const code = String(100000 + i * 7);
    return { code, body: JSON.stringify({ from: 'Microsoft', text: `Ihr Microsoft-Sicherheitscode lautet ${code}`, id: `lat-${i}-${code}` }) };
  };

  const wsLat = [];
  const postLat = [];
  for (let i = 0; i < LAT_N + 10; i++) {
    const { code, body } = sms(i);
    const got = new Promise((r) => waiters.set(code, r));
    const t0 = performance.now();
    const res = await request(port, { method: 'POST', path: '/api/sms', headers: auth, body, agent });
    const t1 = performance.now();
    const tWs = await got;
    if (res.status !== 200) throw new Error(`POST /api/sms ${res.status}`);
    if (i >= 10) {
      wsLat.push(tWs - t0);
      postLat.push(t1 - t0);
    }
  }

  const waitLat = [];
  let since = Date.now();
  for (let i = 0; i < LAT_N + 10; i++) {
    const { body } = sms(10_000 + i);
    const pending = request(port, { path: `/api/wait?since=${since}`, headers: auth, agent });
    await new Promise((r) => setTimeout(r, 5)); // the long poll is registered on the server
    const t0 = performance.now();
    await request(port, { method: 'POST', path: '/api/sms', headers: auth, body, agent });
    const res = await pending;
    const dt = performance.now() - t0;
    if (!res.body.codes.length) throw new Error('/api/wait returned no code');
    since = res.body.now;
    if (i >= 10) waitLat.push(dt);
  }
  ws.close();
  agent.destroy();
  await new Promise((r) => setTimeout(r, 100));
  const { listeners } = await h.call({ cmd: 'mem' });
  await h.stop();
  const sum = (a) => ({ p50: pct(a, 50), p95: pct(a, 95), max: Math.max(...a) });
  results.latency = { postResponse: sum(postLat), websocket: sum(wsLat), wait: sum(waitLat), storeListenersAfter: listeners };
  for (const [label, s] of [['POST /api/sms response', results.latency.postResponse], ['POST -> WebSocket "code" message', results.latency.websocket], ['POST -> /api/wait answer', results.latency.wait]]) {
    row(label, `p50 ${ms(s.p50)} ms  p95 ${ms(s.p95)} ms  max ${ms(s.max)} ms`);
  }
  row('store listeners left after all long polls', `${listeners} (2 = only the WebSocket broadcast)`);
}

// ------------------------------------------------------------------------------------------- extraction (in process)
function throughput() {
  section('Extraction throughput (extractCode + resolveOrigin + senderVerified), in process');
  const { extractCode } = require(path.join(ROOT, 'src', 'extract'));
  const { resolveOrigin, registrable } = require(path.join(ROOT, 'src', 'services'));
  const { senderVerified } = require(path.join(ROOT, 'src', 'mailauth'));
  const pipeline = (msg) => {
    const text = [msg.subject, msg.text].filter(Boolean).join('\n');
    const found = extractCode(text);
    if (!found) return null;
    const origin = resolveOrigin({ source: msg.source, from: msg.from, text, originDomain: found.originDomain });
    if (msg.source !== 'sms') senderVerified(msg.authResults, registrable(String(msg.from).split('@').pop()));
    return { code: found.code, domains: origin.domains };
  };
  const runFor = (fn, budgetMs) => {
    for (let t = performance.now(); performance.now() - t < budgetMs / 5; ) fn(); // warm-up
    let n = 0;
    const t0 = performance.now();
    let t = t0;
    while (t - t0 < budgetMs) {
      fn();
      n++;
      t = performance.now();
    }
    return (n * 1000) / (t - t0);
  };
  const budget = QUICK ? 300 : 1000;
  const out = {};
  const sms = corpus.smsCases(ROOT);
  let i = 0;
  out['SMS (shared fixtures)'] = { perSec: runFor(() => pipeline(sms[i++ % sms.length]), budget), found: sms.filter((s) => pipeline(s)).length + `/${sms.length}` };
  for (const { name, msg } of [...corpus.mails(20 * 1024), ...corpus.mails(100 * 1024), corpus.oneLineTable(200 * 1024)]) {
    const r = pipeline(msg);
    out[name] = { perSec: runFor(() => pipeline(msg), budget), found: r ? r.code : null };
  }
  results.throughput = out;
  for (const [k, v] of Object.entries(out)) row(k, `${Math.round(v.perSec).toLocaleString('en-US').padStart(9)} msg/s   (found: ${v.found})`);
}

// ----------------------------------------------------------------------------------------------------- Gmail
function gmail() {
  section(`Gmail: mails through src/sources/gmail.js, fake IMAP server, ${GMAIL_N} mails each, one process per kind`);
  const { SCENARIOS } = require('./gmail');
  const out = {};
  const kb = (b) => `${(b / 1024).toFixed(1)} KB`;
  const RTT_MS = 30;
  const MBIT = 50;
  for (const name of Object.keys(SCENARIOS)) {
    const r = spawnSync(process.execPath, ['--expose-gc', path.join(__dirname, 'gmail.js'), ROOT, name, String(GMAIL_N)], { cwd: ROOT, encoding: 'utf8' });
    if (r.status !== 0) throw new Error(`gmail bench ${name} failed: ${r.stderr}`);
    const m = JSON.parse(r.stdout.trim().split('\n').pop());
    // Modelled time to the code over a real connection: CPU work + one round trip per FETCH + transfer
    m.modelledMs = m.wallMs + m.fetchesPerMail * RTT_MS + (m.bytesPerMail * 8) / (MBIT * 1e3);
    out[name] = m;
    const unit = m.unit || 'mail';
    console.log(`  ${name} (${kb(m.mailBytes)})`);
    row(`    per ${unit}: wall / CPU (no network)`, `${ms(m.wallMs)} ms / ${ms(m.cpuMs)} ms${m.found ? '' : '   CODE NOT FOUND'}`);
    row(`    per ${unit}: fetched from the server`, `${kb(m.bytesPerMail)} in ${m.fetchesPerMail} FETCH`);
    row(`    per ${unit}: with ${RTT_MS} ms RTT, ${MBIT} Mbit/s`, `${ms(m.modelledMs)} ms`);
    row(`    peak RSS increase / heap after a ${unit}`, `${mb(m.peakRssIncrease)} MB / ${mb(m.heapAfterMail)} MB`);
  }
  results.gmail = out;
}

// --------------------------------------------------------------------------------------------------- Outlook
function outlook() {
  const RTT_MS = 30;
  const MBIT = 50;
  section(`Outlook: polls of src/sources/outlook.js, fake Microsoft Graph (${RTT_MS} ms RTT, ${MBIT} Mbit/s), ${OUTLOOK_N} polls each`);
  const { SCENARIOS } = require('./outlook');
  const out = {};
  const kb = (b) => `${(b / 1024).toFixed(1)} KB`;
  for (const name of Object.keys(SCENARIOS)) {
    const r = spawnSync(process.execPath, ['--expose-gc', path.join(__dirname, 'outlook.js'), ROOT, name, String(OUTLOOK_N), String(RTT_MS), String(MBIT)], { cwd: ROOT, encoding: 'utf8' });
    if (r.status !== 0) throw new Error(`outlook bench ${name} failed: ${r.stderr}`);
    const m = JSON.parse(r.stdout.trim().split('\n').pop());
    out[name] = m;
    const kinds = Object.entries(m.kinds).map(([k, v]) => `${v} ${k}`).join(', ');
    console.log(`  ${name}`);
    row('    per poll: wall (modelled network)', `${ms(m.wallMs)} ms${m.toCodeMs != null ? `, new mail handed on after ${ms(m.toCodeMs)} ms` : ''}${m.found ? '' : '   CODE NOT FOUND'}`);
    row('    per poll: fetched from Graph', `${kb(m.bytesPerPoll)} in ${m.requestsPerPoll} requests (${kinds})`);
    row('    per poll: CPU', `${ms(m.cpuMs)} ms`);
    if (m.warnings.length) row('    warnings', m.warnings.join(' | '));
  }
  results.outlook = out;
}

// ------------------------------------------------------------------------------------------------ node_modules
function dirSize(dir) {
  let bytes = 0;
  let files = 0;
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) {
      const s = dirSize(p);
      bytes += s.bytes;
      files += s.files;
    } else if (e.isFile()) {
      bytes += fs.statSync(p).size;
      files++;
    }
  }
  return { bytes, files };
}

function modules() {
  section('node_modules');
  const nm = path.join(ROOT, 'node_modules');
  const s = dirSize(nm);
  const lock = JSON.parse(fs.readFileSync(path.join(ROOT, 'package-lock.json'), 'utf8'));
  const packages = Object.keys(lock.packages || {}).filter((k) => k.startsWith('node_modules/')).length;
  results.nodeModules = { bytes: s.bytes, files: s.files, packages };
  row('size on disk', `${mb(s.bytes)} MB in ${s.files} files`);
  row('packages in package-lock.json', String(packages));
  if (flag('--install')) {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'codehop-install-'));
    for (const f of ['package.json', 'package-lock.json']) fs.copyFileSync(path.join(ROOT, f), path.join(dir, f));
    const t0 = performance.now();
    execFileSync(process.platform === 'win32' ? 'npm.cmd' : 'npm', ['ci', '--prefer-offline', '--no-audit', '--no-fund'], { cwd: dir, stdio: 'ignore', shell: process.platform === 'win32' });
    results.nodeModules.installMs = performance.now() - t0;
    row('npm ci (warm cache)', `${(results.nodeModules.installMs / 1000).toFixed(1)} s`);
    fs.rmSync(dir, { recursive: true, force: true });
  }
}

async function main() {
  console.log(`Codehop companion benchmark - ${ROOT}\nNode ${process.version}, ${os.cpus()[0].model}, ${results.platform}`);
  const run = (name) => !ONLY.length || ONLY.includes(name);
  if (run('require')) requireTimes();
  if (run('startup')) await startup();
  if (run('memory')) await memory();
  if (run('throughput')) throughput();
  if (run('gmail')) gmail();
  if (run('outlook')) outlook();
  if (run('latency')) await latency();
  if (run('modules')) modules();
  if (run('idle')) await idle();
  const json = option('--json');
  if (json) fs.writeFileSync(json, JSON.stringify(results, null, 2));
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
