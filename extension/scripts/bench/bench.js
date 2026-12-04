'use strict';

// Performance benchmark for the extension in a real Chromium, driven over the DevTools protocol (no npm
// dependencies: Node 22+ for the built-in WebSocket). Not part of `node --test` and not shipped (scripts/ is
// left out of the store ZIP).
//
//   node scripts/bench/bench.js                      all scenarios, 5 runs each, median
//   node scripts/bench/bench.js --runs 3 --json out.json
//   node scripts/bench/bench.js --only simple,frames20
//   node scripts/bench/bench.js --compare before.json after.json   before/after table
//   --files / --fns: also print self time per extension file / the busiest extension functions
//
// Chromium: set CHROME to chrome.exe / chromium; otherwise the newest Playwright Chromium under
// %LOCALAPPDATA%\ms-playwright (or ~/.cache/ms-playwright) is used. Branded Google Chrome 137+ ignores
// --load-extension, so use Chromium or Chrome for Testing.
//
// What is measured, per page scenario (each run once with the extension and once without, same pages):
//   extCpuMs   CPU time sampled inside the extension's content scripts (Profiler, 100 us samples, self time
//              of every function whose script URL is chrome-extension://...), whole scenario incl. startup
//   taskMs     extra main-thread task time of the page with the extension (Performance.getMetrics delta)
//   layoutMs   extra layout + style recalculation time with the extension
//   heapKB     extra JS heap after a forced GC (extension minus control)
//   frames     frames the content scripts were injected into (isolated worlds of the extension)
// Service worker: messages and storage.local reads per scenario, SW CPU while a code field is found and a
// code arrives, periodic alarms. Popup: open-to-render time with 5 codes. Package: bytes of the store ZIP.
// Navigation (nav): keepalive alarm and registered tabs after a tab with a code field moved on (pushState,
// then another document), and whether focusing ordinary fields there restarts the mailbox polling.

const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const http = require('node:http');
const zlib = require('node:zlib');
const { spawn, execFileSync } = require('node:child_process');

const REPO_EXT = path.resolve(__dirname, '..', '..');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ------------------------------------------------------------------ arguments

const argv = process.argv.slice(2);
const opt = (name, def) => {
  const i = argv.indexOf(name);
  return i >= 0 ? argv[i + 1] : def;
};
const RUNS = Number(opt('--runs', 5));
const ONLY = opt('--only', '') ? opt('--only', '').split(',') : null;
const JSON_OUT = opt('--json', '');
// --ext <dir>: benchmark another copy of the extension (e.g. a snapshot taken before a change)
const EXT = path.resolve(opt('--ext', REPO_EXT));

// ------------------------------------------------------------------ test pages

const FILLER = (n) =>
  Array.from({ length: n }, (_, i) => `<div class="r"><span>Row ${i}</span> <b>item</b> <i>${i % 7}</i></div>`).join('');

// A defined custom element with an open shadow root (as Lit, Stencil or Shoelace components have)
const DEFINE_CARD = `customElements.define('x-card', class extends HTMLElement {
    constructor() { super(); this.attachShadow({ mode: 'open' }).innerHTML = '<span>card</span><b>live</b>'; }
  });`;

const HEAVY_SCRIPT = (mode) => `
<script>
  // ~5,000 nodes, then 200 nodes removed and 200 added every 100 ms for 10 s
  ${mode === 'shadow' ? DEFINE_CARD : ''}
  const box = document.getElementById('box');
  const make = (i) => {
    const row = document.createElement(${mode === 'custom' ? "'x-row'" : mode === 'shadow' ? "'x-card'" : "'div'"});
    row.className = 'r';
    row.innerHTML = '<span>Row ' + i + '</span> <b>live</b>' + ${mode === 'inputs' ? "' <input class=\"cell\" value=\"' + i + '\">'" : "''"};
    return row;
  };
  for (let i = 0; i < 1650; i++) box.appendChild(make(i));
  let n = 0;
  const t = setInterval(() => {
    for (let i = 0; i < 200 && box.firstChild; i++) box.firstChild.remove();
    const frag = document.createDocumentFragment();
    for (let i = 0; i < 200; i++) frag.appendChild(make(n++));
    box.appendChild(frag);
    // attribute churn the observer must ignore cheaply
    box.lastChild.classList.toggle('hot');
  }, 100);
  setTimeout(() => clearInterval(t), 10000);
</script>`;

// A long feed of custom elements that keeps growing: 1,650 rows, then 10 rows appended every 100 ms for 10 s,
// every tenth of them a component with an open shadow root (nothing is removed)
const FEED_SCRIPT = `
<script>
  ${DEFINE_CARD}
  const box = document.getElementById('box');
  const make = (i) => {
    const row = document.createElement(i % 10 ? 'x-row' : 'x-card');
    row.className = 'r';
    row.innerHTML = '<span>Row ' + i + '</span> <b>item</b>';
    return row;
  };
  for (let i = 0; i < 1650; i++) box.appendChild(make(i));
  let n = 1650;
  const t = setInterval(() => {
    const frag = document.createDocumentFragment();
    for (let i = 0; i < 10; i++) frag.appendChild(make(n++));
    box.appendChild(frag);
  }, 100);
  setTimeout(() => clearInterval(t), 10000);
</script>`;

const PAGES = {
  '/simple': () => `<!doctype html><title>Article</title><body><h1>News</h1>${FILLER(60)}
    <form><input type="email" name="email" placeholder="E-mail"> <input type="password" name="password"> <button>Sign in</button></form>
    <input type="search" name="q" placeholder="Search"></body>`,
  '/heavy-plain': () => `<!doctype html><title>Feed</title><body><div id="box"></div>${HEAVY_SCRIPT('plain')}</body>`,
  '/heavy-custom': () => `<!doctype html><title>Feed</title><body><div id="box"></div>${HEAVY_SCRIPT('custom')}</body>`,
  '/heavy-inputs': () => `<!doctype html><title>Grid</title><body><div id="box"></div>${HEAVY_SCRIPT('inputs')}</body>`,
  '/heavy-shadow': () => `<!doctype html><title>Cards</title><body><div id="box"></div>${HEAVY_SCRIPT('shadow')}</body>`,
  '/feed-custom': () => `<!doctype html><title>Feed</title><body><div id="box"></div>${FEED_SCRIPT}</body>`,
  '/frames20': () => `<!doctype html><title>Frames</title><body><h1>Embeds</h1>${Array.from(
    { length: 20 },
    (_, i) => `<iframe src="/frame?i=${i}" width="300" height="120"></iframe>`
  ).join('')}</body>`,
  '/frame': () => `<!doctype html><body><p>Widget</p>${FILLER(10)}<input name="newsletter" placeholder="Your e-mail"><button>OK</button></body>`,
  '/focus': () => `<!doctype html><title>Checkout</title><body><form>${[
    'first-name', 'last-name', 'street', 'city', 'zip', 'email', 'phone', 'company', 'notes', 'coupon',
    'title', 'comment', 'nickname', 'website', 'reference', 'department', 'floor', 'room', 'country', 'state',
  ].map((n) => `<label>${n} <input name="${n}" type="${n === 'email' ? 'email' : 'text'}"></label><br>`).join('')}</form></body>`,
  '/otp': () => `<!doctype html><title>Sign in</title><body><h2>Enter code</h2>${FILLER(40)}
    <form action="/done"><input name="otc" autocomplete="one-time-code" inputmode="numeric" maxlength="8"><button>Verify</button></form></body>`,
  '/otp-split': () => `<!doctype html><title>Verify</title><body><h2>Enter verification code</h2>${FILLER(40)}<div id="boxes">${'<input maxlength="1" inputmode="numeric" style="width:30px">'.repeat(6)}</div><button>Verify</button></body>`,
  '/done': () => '<!doctype html><title>done</title><h1>done</h1>',
};

function pageServer() {
  return new Promise((resolve) => {
    const srv = http.createServer((req, res) => {
      const p = new URL(req.url, 'http://x').pathname;
      const page = PAGES[p];
      res.writeHead(page ? 200 : 404, { 'content-type': 'text/html; charset=utf-8', 'cache-control': 'no-store' });
      res.end(page ? page() : 'not found');
    });
    srv.listen(0, '127.0.0.1', () => resolve(srv));
  });
}

// ------------------------------------------------------------------ Chromium + CDP

function findChrome() {
  if (process.env.CHROME) return process.env.CHROME;
  const roots = [
    process.env.LOCALAPPDATA && path.join(process.env.LOCALAPPDATA, 'ms-playwright'),
    path.join(os.homedir(), '.cache', 'ms-playwright'),
    path.join(os.homedir(), 'Library', 'Caches', 'ms-playwright'),
  ].filter(Boolean);
  for (const root of roots) {
    if (!fs.existsSync(root)) continue;
    const dirs = fs.readdirSync(root).filter((d) => /^chromium-\d+$/.test(d)).sort((a, b) => b.split('-')[1] - a.split('-')[1]);
    for (const d of dirs) {
      for (const rel of ['chrome-win64/chrome.exe', 'chrome-win/chrome.exe', 'chrome-linux64/chrome', 'chrome-linux/chrome',
        'chrome-mac/Chromium.app/Contents/MacOS/Chromium']) {
        const p = path.join(root, d, rel);
        if (fs.existsSync(p)) return p;
      }
    }
  }
  throw new Error('No Chromium found: set CHROME');
}

class Cdp {
  constructor(url) {
    this.ws = new WebSocket(url);
    this.seq = 0;
    this.pending = new Map();
    this.handlers = [];
    this.ws.onmessage = (ev) => {
      const m = JSON.parse(ev.data);
      if (m.id && this.pending.has(m.id)) {
        const { resolve, reject } = this.pending.get(m.id);
        this.pending.delete(m.id);
        if (m.error) reject(new Error(`${m.error.message} (${m.error.code})`));
        else resolve(m.result);
      } else if (m.method) for (const h of this.handlers) h(m);
    };
  }
  open() {
    return new Promise((resolve, reject) => {
      this.ws.onopen = resolve;
      this.ws.onerror = reject;
    });
  }
  send(method, params = {}, sessionId) {
    const id = ++this.seq;
    this.ws.send(JSON.stringify({ id, method, params, sessionId }));
    return new Promise((resolve, reject) => this.pending.set(id, { resolve, reject }));
  }
  on(fn) {
    this.handlers.push(fn);
    return () => (this.handlers = this.handlers.filter((h) => h !== fn));
  }
  waitFor(pred, ms = 15000) {
    return new Promise((resolve, reject) => {
      const off = this.on((m) => {
        if (pred(m)) {
          clearTimeout(timer);
          off();
          resolve(m);
        }
      });
      const timer = setTimeout(() => {
        off();
        reject(new Error('timeout waiting for event'));
      }, ms);
    });
  }
}

/** Extension ID from the manifest key (sha256 of the public key, first 32 hex digits as a-p) */
function extensionId() {
  const { key } = JSON.parse(fs.readFileSync(path.join(EXT, 'manifest.json'), 'utf8'));
  const hex = require('node:crypto').createHash('sha256').update(Buffer.from(key, 'base64')).digest('hex').slice(0, 32);
  return [...hex].map((c) => String.fromCharCode(97 + parseInt(c, 16))).join('');
}

async function launch(withExtension) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'codehop-bench-'));
  const args = [
    '--headless=new',
    `--user-data-dir=${dir}`,
    '--remote-debugging-port=0',
    '--no-first-run',
    '--no-default-browser-check',
    '--disable-background-networking',
    '--disable-component-update',
    '--disable-sync',
    '--host-resolver-rules=MAP *.test 127.0.0.1',
    '--window-size=1200,800',
    ...(withExtension ? [`--disable-extensions-except=${EXT}`, `--load-extension=${EXT}`] : ['--disable-extensions']),
    'about:blank',
  ];
  const proc = spawn(findChrome(), args, { stdio: 'ignore' });
  const portFile = path.join(dir, 'DevToolsActivePort');
  for (let i = 0; i < 200 && !fs.existsSync(portFile); i++) await sleep(50);
  await sleep(100);
  const [port, wsPath] = fs.readFileSync(portFile, 'utf8').trim().split('\n');
  const cdp = new Cdp(`ws://127.0.0.1:${port}${wsPath}`);
  await cdp.open();
  const browser = { proc, dir, cdp, sw: null, extId: null };
  if (withExtension) {
    for (let i = 0; i < 100 && !browser.sw; i++) {
      const { targetInfos } = await cdp.send('Target.getTargets');
      const t = targetInfos.find((x) => x.type === 'service_worker' && x.url.startsWith(`chrome-extension://${extensionId()}/`));
      if (t) {
        browser.extId = new URL(t.url).host;
        const { sessionId } = await cdp.send('Target.attachToTarget', { targetId: t.targetId, flatten: true });
        browser.sw = sessionId;
      } else await sleep(100);
    }
    if (!browser.sw) throw new Error('extension service worker not found');
    // The options page opens on install and polls the worker while open: close it so counts stay clean
    // (it opens a moment after the worker started: wait for it up to 3 s)
    for (let i = 0, closed = false; i < 30 && !closed; i++) {
      for (const t of (await cdp.send('Target.getTargets')).targetInfos) {
        if (t.type === 'page' && t.url.startsWith(`chrome-extension://${browser.extId}/`)) {
          await cdp.send('Target.closeTarget', { targetId: t.targetId });
          closed = true;
        }
      }
      if (!closed) await sleep(100);
    }
    await cdp.send('Runtime.enable', {}, browser.sw);
    // background.js evaluated, codes restored, listeners in place
    for (let i = 0; i < 100 && !(await swEval(browser, "typeof ready !== 'undefined'")); i++) await sleep(50);
    await swEval(browser, 'ready.then(() => true)');
    // Counters: messages by type and storage.local reads (wrapping the method the worker calls)
    await swEval(
      browser,
      `(() => {
        if (self.__bench) return;
        self.__bench = { msgs: {}, localGets: 0, sessionGets: 0 };
        chrome.runtime.onMessage.addListener((m) => { __bench.msgs[m.type] = (__bench.msgs[m.type] || 0) + 1; });
        const g = chrome.storage.local.get.bind(chrome.storage.local);
        chrome.storage.local.get = (...a) => { __bench.localGets++; return g(...a); };
        const s = chrome.storage.session.get.bind(chrome.storage.session);
        chrome.storage.session.get = (...a) => { __bench.sessionGets++; return s(...a); };
      })()`
    );
  }
  return browser;
}

async function close(browser) {
  try {
    await browser.cdp.send('Browser.close');
  } catch {}
  await new Promise((r) => {
    if (browser.proc.exitCode != null) return r();
    browser.proc.once('exit', r);
    setTimeout(r, 3000);
  });
  try {
    fs.rmSync(browser.dir, { recursive: true, force: true, maxRetries: 5 });
  } catch {}
}

async function swEval(browser, expression) {
  const r = await browser.cdp.send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }, browser.sw);
  if (r.exceptionDetails) throw new Error('SW: ' + JSON.stringify(r.exceptionDetails).slice(0, 300));
  return r.result.value;
}

async function evalIn(cdp, sessionId, expression) {
  const r = await cdp.send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }, sessionId);
  if (r.exceptionDetails) throw new Error('page: ' + JSON.stringify(r.exceptionDetails).slice(0, 300));
  return r.result.value;
}

// ------------------------------------------------------------------ measuring

/** Self time per script URL from a CPU profile (ms) */
function selfTimeByUrl(profile) {
  const byId = new Map(profile.nodes.map((n) => [n.id, n]));
  const out = {};
  const { samples = [], timeDeltas = [] } = profile;
  for (let i = 0; i < samples.length; i++) {
    const node = byId.get(samples[i]);
    // the delta after a sample is the time spent in it
    const dt = (timeDeltas[i + 1] || 0) / 1000;
    const key = node.callFrame.url || node.callFrame.functionName || '(native)';
    out[key] = (out[key] || 0) + dt;
  }
  return out;
}

/** Self time per extension function (file:line name), for --fns */
function selfTimeByFunction(profile) {
  const byId = new Map(profile.nodes.map((n) => [n.id, n]));
  const out = {};
  const { samples = [], timeDeltas = [] } = profile;
  for (let i = 0; i < samples.length; i++) {
    const cf = byId.get(samples[i]).callFrame;
    if (!cf.url.startsWith('chrome-extension://')) continue;
    const key = `${new URL(cf.url).pathname.slice(1)}:${cf.lineNumber + 1} ${cf.functionName || '(anonymous)'}`;
    out[key] = (out[key] || 0) + (timeDeltas[i + 1] || 0) / 1000;
  }
  return out;
}

function extTime(byUrl) {
  const files = {};
  let total = 0;
  for (const [url, ms] of Object.entries(byUrl)) {
    if (!url.startsWith('chrome-extension://')) continue;
    const f = new URL(url).pathname.slice(1);
    files[f] = (files[f] || 0) + ms;
    total += ms;
  }
  return { total, files };
}

function metricsMap(m) {
  return Object.fromEntries(m.metrics.map((x) => [x.name, x.value]));
}

/** One page scenario in one browser: profile + metrics around the whole page life */
async function runPage(browser, url, { waitMs, after }) {
  const { cdp } = browser;
  const { targetId } = await cdp.send('Target.createTarget', { url: 'about:blank' });
  const { sessionId } = await cdp.send('Target.attachToTarget', { targetId, flatten: true });
  const extContexts = new Set();
  const off = cdp.on((m) => {
    if (m.sessionId !== sessionId || m.method !== 'Runtime.executionContextCreated') return;
    const c = m.params.context;
    if (c.auxData && c.auxData.type === 'isolated' && browser.extId && c.origin.includes(browser.extId)) extContexts.add(c.uniqueId);
    else if (c.auxData && c.auxData.type === 'isolated' && c.name === 'Codehop') extContexts.add(c.uniqueId);
  });
  await cdp.send('Page.enable', {}, sessionId);
  await cdp.send('Runtime.enable', {}, sessionId);
  await cdp.send('Performance.enable', {}, sessionId);
  await cdp.send('Profiler.enable', {}, sessionId);
  await cdp.send('Profiler.setSamplingInterval', { interval: 100 }, sessionId);
  await cdp.send('HeapProfiler.enable', {}, sessionId);
  const m0 = metricsMap(await cdp.send('Performance.getMetrics', {}, sessionId));
  await cdp.send('Profiler.start', {}, sessionId);
  const loaded = cdp.waitFor((m) => m.sessionId === sessionId && m.method === 'Page.loadEventFired');
  await cdp.send('Page.navigate', { url }, sessionId);
  await loaded;
  await sleep(waitMs);
  const extra = after ? await after({ cdp, sessionId }) : {};
  const { profile } = await cdp.send('Profiler.stop', {}, sessionId);
  await cdp.send('HeapProfiler.collectGarbage', {}, sessionId);
  await cdp.send('HeapProfiler.collectGarbage', {}, sessionId);
  const m1 = metricsMap(await cdp.send('Performance.getMetrics', {}, sessionId));
  off();
  await cdp.send('Target.closeTarget', { targetId });
  const ext = extTime(selfTimeByUrl(profile));
  if (argv.includes('--fns')) {
    // --fns: the extension's functions with the most self time in this run
    const fns = Object.entries(selfTimeByFunction(profile)).sort((a, b) => b[1] - a[1]).slice(0, 8);
    console.log('              ' + fns.map(([k, ms]) => `${k} ${ms.toFixed(2)}`).join(', '));
  }
  return {
    extCpuMs: ext.total,
    extFiles: ext.files,
    taskMs: (m1.TaskDuration - m0.TaskDuration) * 1000,
    scriptMs: (m1.ScriptDuration - m0.ScriptDuration) * 1000,
    layoutMs: (m1.LayoutDuration - m0.LayoutDuration + m1.RecalcStyleDuration - m0.RecalcStyleDuration) * 1000,
    heapKB: m1.JSHeapUsedSize / 1024,
    frames: extContexts.size,
    ...extra,
  };
}

const median = (xs) => {
  const s = xs.filter((x) => Number.isFinite(x)).sort((a, b) => a - b);
  if (!s.length) return NaN;
  const m = s.length >> 1;
  return s.length % 2 ? s[m] : (s[m - 1] + s[m]) / 2;
};

// ------------------------------------------------------------------ scenarios

async function swCounters(browser) {
  return swEval(browser, 'JSON.parse(JSON.stringify(self.__bench))');
}

async function swReset(browser) {
  await swEval(browser, `(() => { __bench.msgs = {}; __bench.localGets = 0; __bench.sessionGets = 0; })()`);
}

function contentScriptBytes() {
  const m = JSON.parse(fs.readFileSync(path.join(EXT, 'manifest.json'), 'utf8'));
  let bytes = 0;
  for (const cs of m.content_scripts || []) for (const f of cs.js || []) bytes += fs.statSync(path.join(EXT, f)).size;
  return bytes;
}

const PAGE_SCENARIOS = {
  simple: { path: '/simple', waitMs: 1500 },
  'heavy-plain': { path: '/heavy-plain', waitMs: 10500 },
  'heavy-custom': { path: '/heavy-custom', waitMs: 10500 },
  'heavy-inputs': { path: '/heavy-inputs', waitMs: 10500 },
  'heavy-shadow': { path: '/heavy-shadow', waitMs: 10500 },
  'feed-custom': { path: '/feed-custom', waitMs: 10500 },
  frames20: { path: '/frames20', waitMs: 2000 },
  focus: {
    path: '/focus',
    waitMs: 800,
    after: async ({ cdp, sessionId }) => {
      // the user tabs through 20 ordinary form fields (no code field on the page)
      await evalIn(cdp, sessionId, `(async () => { for (const i of document.querySelectorAll('input')) { i.focus(); await new Promise(r => setTimeout(r, 40)); } })()`);
      await sleep(300);
      return {};
    },
  },
  otp: {
    path: '/otp',
    host: 'login.evil.test',
    waitMs: 800,
    after: async ({ cdp, sessionId }) => {
      await evalIn(cdp, sessionId, `document.querySelector('input').focus()`);
      await sleep(400);
      return {};
    },
  },
  'otp-split': { path: '/otp-split', waitMs: 1200 },
};

async function pageScenario(name, sc, port, extBrowser, ctlBrowser) {
  const url = `http://${sc.host || '127.0.0.1'}:${port}${sc.path}`;
  const runs = [];
  for (let i = 0; i < RUNS; i++) {
    if (extBrowser.sw) await swReset(extBrowser);
    const e = await runPage(extBrowser, url, sc);
    const sw = extBrowser.sw ? await swCounters(extBrowser) : null;
    const c = await runPage(ctlBrowser, url, sc);
    runs.push({
      extCpuMs: e.extCpuMs,
      taskMs: e.taskMs - c.taskMs,
      layoutMs: e.layoutMs - c.layoutMs,
      heapKB: e.heapKB - c.heapKB,
      frames: e.frames,
      swMsgs: sw ? Object.values(sw.msgs).reduce((a, b) => a + b, 0) : 0,
      swLocalGets: sw ? sw.localGets : 0,
      extFiles: e.extFiles,
      msgTypes: sw ? sw.msgs : {},
    });
  }
  const files = {};
  for (const r of runs) for (const [f, ms] of Object.entries(r.extFiles)) (files[f] = files[f] || []).push(ms);
  const res = {
    extCpuMs: median(runs.map((r) => r.extCpuMs)),
    taskMs: median(runs.map((r) => r.taskMs)),
    layoutMs: median(runs.map((r) => r.layoutMs)),
    heapKB: median(runs.map((r) => r.heapKB)),
    frames: median(runs.map((r) => r.frames)),
    injectedKB: (median(runs.map((r) => r.frames)) * contentScriptBytes()) / 1024,
    swMsgs: median(runs.map((r) => r.swMsgs)),
    swLocalGets: median(runs.map((r) => r.swLocalGets)),
    msgTypes: runs[0].msgTypes,
    files: Object.fromEntries(Object.entries(files).map(([f, xs]) => [f, median(xs)])),
  };
  console.log(`${name.padEnd(13)} ext CPU ${res.extCpuMs.toFixed(2)} ms  +task ${res.taskMs.toFixed(1)} ms  +layout ${res.layoutMs.toFixed(2)} ms  +heap ${res.heapKB.toFixed(0)} KB  frames ${res.frames}  SW msgs ${res.swMsgs} (local reads ${res.swLocalGets})`);
  if (argv.includes("--files")) console.log("              " + Object.entries(res.files).map(([f, ms]) => `${f} ${ms.toFixed(2)}`).join(", ") + "  " + JSON.stringify(res.msgTypes));
  return res;
}

/** SW CPU and messages: a page finds a code field, then a code arrives that belongs to another site */
async function burstScenario(port, browser) {
  const runs = [];
  for (let i = 0; i < RUNS; i++) {
    await swReset(browser);
    const { cdp } = browser;
    await cdp.send('Profiler.enable', {}, browser.sw);
    await cdp.send('Profiler.setSamplingInterval', { interval: 100 }, browser.sw);
    await cdp.send('Profiler.start', {}, browser.sw);
    const { targetId } = await cdp.send('Target.createTarget', { url: `http://login.evil.test:${port}/otp` });
    await sleep(1200);
    // a code arrives (as from a mail poll) for contoso.test: masked suggestion bar on evil.test
    const now = Date.now();
    await swEval(
      browser,
      `addMailCode({ id: 'bench:${now}', code: '482913', source: 'gmail', from: 'Contoso <no-reply@contoso.test>', serviceId: 'contoso',
        serviceName: 'Contoso', domains: ['contoso.test'], autoSubmit: true, verified: true, receivedAt: ${now}, expiresAt: ${now} + 600000, used: false })`
    );
    await sleep(800);
    const { profile } = await cdp.send('Profiler.stop', {}, browser.sw);
    const byUrl = selfTimeByUrl(profile);
    const busy = Object.entries(byUrl).filter(([k]) => !/^\((idle|program|garbage collector)\)$/.test(k)).reduce((a, [, v]) => a + v, 0);
    const sw = await swCounters(browser);
    await cdp.send('Target.closeTarget', { targetId });
    await swEval(browser, `(() => { codes = []; persist(); })()`);
    runs.push({ swCpuMs: busy, msgs: Object.values(sw.msgs).reduce((a, b) => a + b, 0), localGets: sw.localGets, sessionGets: sw.sessionGets, types: sw.msgs });
  }
  const res = {
    swCpuMs: median(runs.map((r) => r.swCpuMs)),
    swMsgs: median(runs.map((r) => r.msgs)),
    swLocalGets: median(runs.map((r) => r.localGets)),
    types: runs[0].types,
  };
  console.log(`burst         SW CPU ${res.swCpuMs.toFixed(2)} ms  msgs ${res.swMsgs}  storage.local reads ${res.swLocalGets}  ${JSON.stringify(res.types)}`);
  return res;
}

/** Periodic wake-ups of the worker in a fresh profile with nothing configured (no companion, no codes) */
async function alarmsScenario() {
  const browser = await launch(true);
  try {
    await sleep(1500);
    const alarms = await swEval(browser, `chrome.alarms.getAll()`);
    const perHour = alarms.reduce((a, x) => a + (x.periodInMinutes ? 60 / x.periodInMinutes : 0), 0);
    console.log(`alarms        ${perHour} wake-ups/hour idle (${alarms.map((a) => `${a.name}:${a.periodInMinutes}min`).join(', ')})`);
    return { wakeupsPerHour: perHour, alarms: alarms.map((a) => a.name) };
  } finally {
    await close(browser);
  }
}

/**
 * A tab shows a code field, then moves on (same document first: history.pushState, then to another document,
 * an ordinary form) and stays open. Fresh profile, nothing configured: only the waiting tab needs the keepalive
 * alarm. Afterwards the user tabs through the form's fields: does that start the mailbox polling again?
 */
async function navScenario(port) {
  const browser = await launch(true);
  const { cdp } = browser;
  try {
    await sleep(1000);
    const state = async () => {
      const r = await swEval(
        browser,
        `(async () => ({ keepalive: !!(await chrome.alarms.get('keepalive')), tabs: otpTabs.size, onUpdated: chrome.tabs.onUpdated.hasListeners() }))()`
      );
      return { keepalive: r.keepalive ? 1 : 0, tabs: r.tabs, onUpdated: r.onUpdated ? 1 : 0 };
    };
    const { targetId } = await cdp.send('Target.createTarget', { url: 'about:blank' });
    const { sessionId } = await cdp.send('Target.attachToTarget', { targetId, flatten: true });
    await cdp.send('Page.enable', {}, sessionId);
    const go = async (url) => {
      const loaded = cdp.waitFor((m) => m.sessionId === sessionId && m.method === 'Page.loadEventFired');
      await cdp.send('Page.navigate', { url }, sessionId);
      await loaded;
    };
    await go(`http://127.0.0.1:${port}/otp`);
    await sleep(1500);
    const onField = await state();
    await evalIn(cdp, sessionId, `history.pushState({}, '', '/otp/step2')`);
    await sleep(1000);
    const afterPushState = await state();
    await go(`http://127.0.0.1:${port}/focus`);
    await sleep(2000);
    const afterNav = await state();
    // The first burst is over; does a focus in an ordinary field start a new one?
    const gen0 = await swEval(browser, '(() => { burst.until = 0; clearTimeout(burst.timer); return burst.gen; })()');
    await evalIn(cdp, sessionId, `(async () => { for (const i of document.querySelectorAll('input')) { i.focus(); await new Promise(r => setTimeout(r, 40)); } })()`);
    await sleep(500);
    const restarts = (await swEval(browser, 'burst.gen')) - gen0;
    await cdp.send('Target.closeTarget', { targetId });
    await sleep(500);
    const afterClose = await state();
    const res = {
      onField,
      afterPushState,
      afterNav,
      afterClose,
      pollingRestarts: restarts,
      wakeupsPerHourAfterNav: afterNav.keepalive ? 120 : 0,
    };
    console.log(
      `nav           code field: keepalive ${onField.keepalive}, tabs ${onField.tabs} | pushState: keepalive ${afterPushState.keepalive}, tabs ${afterPushState.tabs} | ` +
        `other page: keepalive ${afterNav.keepalive}, tabs ${afterNav.tabs}, onUpdated listener ${afterNav.onUpdated}, polling restarts on focus ${restarts} | closed: keepalive ${afterClose.keepalive}`
    );
    return res;
  } finally {
    await close(browser);
  }
}

/** Popup open-to-render: navigation start until the code list is filled (5 codes) */
async function popupScenario(browser) {
  const now = Date.now();
  await swEval(
    browser,
    `(() => { for (let i = 0; i < 5; i++) upsert({ id: 'pop:' + i, code: '48291' + i, source: 'sms', from: 'Contoso', serviceId: 'contoso', serviceName: 'Contoso',
      domains: ['contoso.test'], autoSubmit: true, receivedAt: ${now} - i * 1000, expiresAt: ${now} + 600000, used: false }); })()`
  );
  const times = [];
  const { cdp } = browser;
  for (let i = 0; i < RUNS * 2; i++) {
    const { targetId } = await cdp.send('Target.createTarget', { url: 'about:blank' });
    const { sessionId } = await cdp.send('Target.attachToTarget', { targetId, flatten: true });
    await cdp.send('Page.enable', {}, sessionId);
    await cdp.send('Page.addScriptToEvaluateOnNewDocument', {
      source: `new MutationObserver((_, o) => { const l = document.getElementById('list'); if (l && l.children.length) { window.__rendered = performance.now(); o.disconnect(); } }).observe(document, { childList: true, subtree: true });`,
    }, sessionId);
    const loaded = cdp.waitFor((m) => m.sessionId === sessionId && m.method === 'Page.loadEventFired');
    await cdp.send('Page.navigate', { url: `chrome-extension://${browser.extId}/popup.html` }, sessionId);
    await loaded;
    let t = null;
    for (let k = 0; k < 50 && t == null; k++) {
      t = await evalIn(cdp, sessionId, 'window.__rendered ?? null');
      if (t == null) await sleep(20);
    }
    times.push(t);
    await cdp.send('Target.closeTarget', { targetId });
  }
  await swEval(browser, `(() => { codes = []; persist(); })()`);
  const res = { renderMs: median(times) };
  console.log(`popup         open-to-render ${res.renderMs.toFixed(1)} ms (median of ${times.length})`);
  return res;
}

/** Store ZIP: tracked files minus test/ and scripts/ (as in release.yml), deflated */
function packageScenario() {
  let files;
  try {
    files = execFileSync('git', ['ls-files', '-z', '--', '.', ':(exclude)test', ':(exclude)scripts'], { cwd: REPO_EXT, encoding: 'utf8' })
      .split('\0')
      .filter(Boolean);
  } catch {
    files = [];
  }
  // untracked files inside shipped folders would ship too once committed: include them
  let raw = 0;
  let zipped = 0;
  for (const f of files) {
    const p = path.join(EXT, f);
    if (!fs.existsSync(p)) continue;
    const buf = fs.readFileSync(p);
    raw += buf.length;
    zipped += Math.min(buf.length, zlib.deflateRawSync(buf, { level: 9 }).length) + 30 + 46 + 2 * f.length; // local + central headers
  }
  const res = { files: files.length, rawKB: raw / 1024, zipKB: zipped / 1024, contentScriptKB: contentScriptBytes() / 1024 };
  console.log(`package       ${res.files} files, ${res.rawKB.toFixed(1)} KB raw, ~${res.zipKB.toFixed(1)} KB zipped, content scripts ${res.contentScriptKB.toFixed(1)} KB per frame`);
  return res;
}

// ------------------------------------------------------------------ compare

function compare(a, b) {
  const A = JSON.parse(fs.readFileSync(a, 'utf8'));
  const B = JSON.parse(fs.readFileSync(b, 'utf8'));
  const rows = [];
  const pct = (x, y) => (x ? `${(((y - x) / Math.abs(x)) * 100).toFixed(0)}%` : '');
  const add = (label, x, y, digits = 2) => {
    if (x == null && y == null) return;
    rows.push(`| ${label} | ${x == null ? '-' : x.toFixed(digits)} | ${y == null ? '-' : y.toFixed(digits)} | ${x != null && y != null ? pct(x, y) : ''} |`);
  };
  for (const name of Object.keys(PAGE_SCENARIOS)) {
    const x = A.pages && A.pages[name];
    const y = B.pages && B.pages[name];
    if (!x && !y) continue;
    add(`${name}: content-script CPU (ms)`, x && x.extCpuMs, y && y.extCpuMs);
    add(`${name}: extra task time (ms)`, x && x.taskMs, y && y.taskMs, 1);
    add(`${name}: extra layout+style (ms)`, x && x.layoutMs, y && y.layoutMs);
    add(`${name}: extra JS heap (KB)`, x && x.heapKB, y && y.heapKB, 0);
    add(`${name}: injected KB (all frames)`, x && x.injectedKB, y && y.injectedKB, 1);
    add(`${name}: messages to SW`, x && x.swMsgs, y && y.swMsgs, 0);
  }
  if (A.burst || B.burst) {
    add('burst: SW CPU (ms)', A.burst && A.burst.swCpuMs, B.burst && B.burst.swCpuMs);
    add('burst: storage.local reads', A.burst && A.burst.swLocalGets, B.burst && B.burst.swLocalGets, 0);
  }
  if (A.alarms || B.alarms) add('idle SW wake-ups per hour', A.alarms && A.alarms.wakeupsPerHour, B.alarms && B.alarms.wakeupsPerHour, 1);
  if (A.popup || B.popup) add('popup open-to-render (ms)', A.popup && A.popup.renderMs, B.popup && B.popup.renderMs, 1);
  if (A.nav || B.nav) {
    const n = (r, f) => (r && r.nav ? f(r.nav) : null);
    add('nav: tab registered after pushState', n(A, (x) => x.afterPushState.tabs), n(B, (x) => x.afterPushState.tabs), 0);
    add('nav: keepalive alarm after navigating away (1 = on)', n(A, (x) => x.afterNav.keepalive), n(B, (x) => x.afterNav.keepalive), 0);
    add('nav: tabs registered after navigating away', n(A, (x) => x.afterNav.tabs), n(B, (x) => x.afterNav.tabs), 0);
    add('nav: SW wake-ups per hour while that tab stays open', n(A, (x) => x.wakeupsPerHourAfterNav), n(B, (x) => x.wakeupsPerHourAfterNav), 0);
    add('nav: mail polling restarts from focusing ordinary fields', n(A, (x) => x.pollingRestarts), n(B, (x) => x.pollingRestarts), 0);
  }
  if (A.package || B.package) {
    add('content scripts per frame (KB)', A.package && A.package.contentScriptKB, B.package && B.package.contentScriptKB, 1);
    add('store ZIP (KB, approx.)', A.package && A.package.zipKB, B.package && B.package.zipKB, 1);
  }
  console.log('| metric | before | after | change |\n|---|---:|---:|---:|\n' + rows.join('\n'));
}

// ------------------------------------------------------------------ main

async function main() {
  if (argv[0] === '--compare') return compare(argv[1], argv[2]);
  const want = (n) => !ONLY || ONLY.includes(n);
  const srv = await pageServer();
  const port = srv.address().port;
  const out = { date: new Date().toISOString(), runs: RUNS, chrome: findChrome(), pages: {} };
  if (want('package')) out.package = packageScenario();
  const ext = await launch(true);
  const ctl = await launch(false);
  try {
    for (const [name, sc] of Object.entries(PAGE_SCENARIOS)) if (want(name)) out.pages[name] = await pageScenario(name, sc, port, ext, ctl);
    if (want('burst')) out.burst = await burstScenario(port, ext);
    if (want('popup')) out.popup = await popupScenario(ext);
    if (want('alarms')) out.alarms = await alarmsScenario();
    if (want('nav')) out.nav = await navScenario(port);
  } finally {
    await close(ext);
    await close(ctl);
    srv.close();
  }
  if (JSON_OUT) fs.writeFileSync(JSON_OUT, JSON.stringify(out, null, 2));
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
