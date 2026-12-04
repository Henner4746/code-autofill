'use strict';

// Child process of bench.js: runs src/sources/outlook.js of <root> against the fake Microsoft Graph (fake-graph.js)
// and measures one kind of poll. Usage: node --expose-gc outlook.js <root> <scenario> <count> <rttMs> <mbit>
// Prints one JSON line: per poll the wall time (with the modelled round trips and bandwidth), the time until the new
// mail is handed on, CPU time, requests and the bytes Graph sent.
//
// MSAL, the DPAPI secrets and fetch() are replaced, so this works for any checkout and nothing goes to the network.

const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { FakeGraph } = require('./fake-graph');

const [root, scenario, countArg, rttArg, mbitArg] = process.argv.slice(2);
const count = Number(countArg) || 5;
const RTT_MS = Number(rttArg) || 30;
const MBIT = Number(mbitArg) || 50;

// ------------------------------------------------------------------------------------------------- mails

const LOREM = 'Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore. ';
const AR_PASS = 'mx.outlook.com; dkim=pass header.d=example.com; spf=pass smtp.mailfrom=example.com; dmarc=pass action=none header.from=example.com';
// Header block of a mail from outside, roughly as Graph returns internetMessageHeaders (about 6 KB)
const HEADERS = [
  ...Array.from({ length: 8 }, (_, i) => ({ name: 'Received', value: `from relay${i}.example.com (10.0.0.${i}) by mx${i}.outlook.com with Microsoft SMTP Server (version=TLS1_2, cipher=TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384) id 15.20.8000.${i}; Fri, 4 Dec 2026 07:59:5${i} +0000` })),
  { name: 'Authentication-Results', value: AR_PASS },
  { name: 'DKIM-Signature', value: `v=1; a=rsa-sha256; c=relaxed/relaxed; d=example.com; s=s1; h=From:To:Subject:Date; bh=abc; b=${'A'.repeat(1400)}` },
  ...Array.from({ length: 30 }, (_, i) => ({ name: `X-MS-Exchange-Header-${i}`, value: 'x'.repeat(80) })),
];

// Text bodies (Graph converts HTML to text with outlook.body-content-type="text"): newsletters, receipts, notices
const SIZES_KB = [1.5, 3, 6, 10, 18];
const t0 = Date.now();
const iso = (ms) => new Date(ms).toISOString().replace(/\.\d+Z$/, 'Z');

function seed(graph) {
  for (let i = 0; i < 15; i++) {
    const kb = SIZES_KB[i % SIZES_KB.length];
    graph.add('inbox', {
      id: `AAMkAGI2TG93AAA-seen-${String(i).padStart(2, '0')}${'x'.repeat(120)}`,
      from: `news${i}@shop${i}.example`,
      subject: `Newsletter ${i}: offers of the week`,
      body: LOREM.repeat(Math.ceil((kb * 1024) / LOREM.length)).slice(0, kb * 1024),
      // Within the last minute: outlook.js lists what arrived since its previous poll minus 60 s of overlap
      receivedDateTime: iso(t0 - 45_000 + i * 2_000),
      headers: HEADERS,
    });
  }
}

let newId = 0;
function newMail(graph) {
  newId++;
  return graph.add('inbox', {
    id: `AAMkAGI2TG93AAA-new-${String(newId).padStart(3, '0')}${'x'.repeat(117)}`,
    from: 'noreply@accounts.example.com',
    subject: 'Your verification code',
    body: `Hello,\n\nyour verification code is ${482900 + newId}.\nIt expires in 10 minutes.\n\nIf you did not ask for it, ignore this mail.\n`,
    receivedDateTime: iso(Date.now()),
    headers: HEADERS,
  });
}

const SCENARIOS = {
  'poll, 15 seen + 1 new code mail': { newMail: true },
  'poll, 15 seen, nothing new': { newMail: false },
  'first poll after start, 15 new mails': { first: true },
};

// ------------------------------------------------------------------------------------------------- run

async function run() {
  const stub = (request, exports) => {
    const file = require.resolve(request, { paths: [path.join(root, 'src', 'sources')] });
    require.cache[file] = { id: file, filename: file, loaded: true, exports };
  };
  stub('@azure/msal-node', {
    PublicClientApplication: class {
      getTokenCache() {
        return { getAllAccounts: async () => [{ username: 'me@outlook.com' }] };
      }
      async acquireTokenSilent() {
        return { accessToken: 'token' };
      }
    },
  });
  stub('@azure/msal-node-extensions', { PersistenceCachePlugin: class {} });
  stub(path.join(root, 'src', 'secrets'), { persistence: async () => ({}) });
  const { startOutlook } = require(path.join(root, 'src', 'sources', 'outlook'));

  const graph = new FakeGraph({ rttMs: RTT_MS, mbit: MBIT });
  global.fetch = graph.fetch;
  seed(graph);

  const got = [];
  const quiet = { info() {}, warn() {}, error() {} };
  const warnings = [];
  const log = { ...quiet, warn: (...a) => warnings.push(a.join(' ')) };
  const until = async (check) => {
    while (!check()) await new Promise((r) => setTimeout(r, 1));
  };
  // A poll is over when Graph has nothing in flight and nothing new starts for a moment
  const settled = async () => {
    for (;;) {
      await until(() => graph.inflight === 0);
      const n = graph.requests.length;
      await new Promise((r) => setTimeout(r, 25));
      if (graph.inflight === 0 && graph.requests.length === n) return;
    }
  };


  const median = (a) => (a.length ? [...a].sort((x, y) => x - y)[Math.floor((a.length - 1) / 2)] : null);
  const report = ({ wall, toCode, cpu, delivered, found }) => {
    const kinds = {};
    for (const r of graph.requests) kinds[r.kind] = (kinds[r.kind] || 0) + 1;
    for (const k of Object.keys(kinds)) kinds[k] /= count;
    process.stdout.write(
      JSON.stringify({
        scenario,
        rttMs: RTT_MS,
        mbit: MBIT,
        wallMs: median(wall),
        toCodeMs: median(toCode),
        cpuMs: (cpu.user + cpu.system) / 1000 / count,
        requestsPerPoll: graph.requests.length / count,
        kinds,
        bytesPerPoll: graph.bytesSent / count,
        delivered: delivered / count,
        found,
        warnings,
      }) + '\n'
    );
  };

  // burst.seconds 0: every nudge starts a poll at once; long intervals: no timer poll gets in between
  const start = () =>
    startOutlook({ clientId: 'bench', pollSeconds: 3600, burst: { seconds: 0, intervalSeconds: 3600 }, onMessage: (m) => got.push({ m, at: performance.now() }), log });
  const wall = [];
  const toCode = [];
  const { newMail: withNew, first } = SCENARIOS[scenario];

  if (first) {
    // A fresh instance each time: its first poll lists the last 10 minutes and finds all 15 mails new
    graph.resetCounters();
    const c0 = process.cpuUsage();
    for (let i = 0; i < count; i++) {
      got.length = 0;
      const t = performance.now();
      const o = start();
      await until(() => got.length >= 15);
      await settled();
      o.stop();
      wall.push(graph.lastResponseAt - t);
      toCode.push(got[14].at - t);
    }
    report({ wall, toCode, cpu: process.cpuUsage(c0), delivered: got.length * count, found: got.length === 15 });
    return;
  }

  const outlook = start();
  await until(() => got.length >= 15);
  await settled(); // the first poll: all 15 mails are new to it
  graph.resetCounters();
  const c0 = process.cpuUsage();
  let previous = null;
  for (let i = 0; i < count; i++) {
    const before = got.length;
    const startReq = graph.requests.length;
    // Always the same 15 seen mails plus one new one: the previous round's new mail leaves the mailbox
    if (previous) graph.remove(previous.value.id);
    if (withNew) previous = newMail(graph);
    const t = performance.now();
    outlook.nudge();
    if (withNew) await until(() => got.length > before);
    await settled();
    if (graph.requests.length === startReq) throw new Error('the nudge started no poll');
    wall.push(graph.lastResponseAt - t);
    if (withNew) toCode.push(got[before].at - t);
  }
  const cpu = process.cpuUsage(c0);
  outlook.stop();
  const last = got.at(-1).m;
  report({
    wall,
    toCode,
    cpu,
    delivered: got.length - 15,
    found: withNew ? /your verification code is \d{6}/.test(last.text) && last.authResults.length === 1 : true,
  });
}

async function main() {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), 'codehop-bench-outlook-'));
  process.env.CODE_AUTOFILL_HOME = home;
  process.env.CODEHOP_LANG = 'en';
  try {
    await run();
  } finally {
    fs.rmSync(home, { recursive: true, force: true });
  }
  setImmediate(() => process.exit(0));
}

if (require.main === module) {
  main().catch((e) => {
    console.error(e);
    process.exit(1);
  });
}

module.exports = { SCENARIOS };
