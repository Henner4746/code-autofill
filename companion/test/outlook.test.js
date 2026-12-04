'use strict';

// Outlook runs extractCode once per mail: the result that decides whether the headers are loaded is handed to
// ingest(), which must come to the same code and the same trust decision as when it searched the text itself.
// MSAL, the DPAPI secrets and Microsoft Graph are replaced; nothing leaves the process.

const test = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');

// --- module stand-ins, installed before outlook.js is loaded
const stub = (request, exports) => {
  const file = require.resolve(request, { paths: [path.join(__dirname, '..', 'src', 'sources')] });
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
stub('../secrets', { persistence: async () => ({}) });

// Count every extractCode call (outlook.js and ingest.js take the function when they are loaded)
const extract = require('../src/extract');
const realExtract = extract.extractCode;
let extractCalls = 0;
extract.extractCode = (text) => {
  extractCalls++;
  return realExtract(text);
};

const { startOutlook } = require('../src/sources/outlook');
const { ingest } = require('../src/ingest');
const { CodeStore } = require('../src/store');

const quiet = { info() {}, warn() {}, error() {} };
const AR_PASS = 'mx.outlook.com; dkim=pass header.d=example.com; dmarc=pass action=none header.from=example.com';

const now = Date.now();
const mail = (id, folder, { from, subject, body, headers }) => ({
  folder,
  headers,
  value: { id, from: { emailAddress: { address: from, name: 'Sender' } }, subject, body: { contentType: 'text', content: body }, receivedDateTime: new Date(now - 1000).toISOString() },
});

const MAILS = [
  mail('a', 'inbox', { from: 'noreply@example.com', subject: 'Your code', body: 'Your verification code is 482913.', headers: [{ name: 'Authentication-Results', value: AR_PASS }] }),
  mail('b', 'inbox', { from: 'noreply@example.com', subject: '', body: 'Ihr Bestätigungscode: 551203', headers: [{ name: 'Authentication-Results', value: AR_PASS }] }),
  mail('c', 'inbox', { from: 'account-security-noreply@accountprotection.microsoft.com', subject: 'Microsoft account security code', body: '', headers: [] }),
  mail('d', 'inbox', { from: 'account-security-noreply@accountprotection.microsoft.com', subject: 'Microsoft account security code 7319', body: 'Security code: 731904', headers: [] }),
  mail('e', 'inbox', { from: 'news@shop.example', subject: 'Winter sale', body: 'Up to 50% off everything until Sunday.', headers: [{ name: 'Authentication-Results', value: AR_PASS }] }),
  mail('f', 'junkemail', { from: 'noreply@example.com', subject: 'Code', body: 'Login code 908172', headers: [{ name: 'Authentication-Results', value: AR_PASS }] }),
  mail('g', 'inbox', { from: 'noreply@example.com', subject: 'Sign-in code 664422', body: '', headers: [{ name: 'Authentication-Results', value: 'mx.outlook.com; dmarc=fail header.from=example.com' }] }),
];

test('outlook: one extractCode per mail, headers only for mails with a code, same result as before', async () => {
  const headerFetches = [];
  const savedFetch = global.fetch;
  global.fetch = async (url) => {
    const u = new URL(url);
    const json = (body) => ({ ok: true, status: 200, headers: new Map(), json: async () => body, text: async () => JSON.stringify(body) });
    const list = /\/mailFolders\/(\w+)\/messages/.exec(u.pathname);
    if (list) return json({ value: MAILS.filter((m) => m.folder === list[1]).map((m) => m.value) });
    const one = /\/messages\/([^/]+)$/.exec(u.pathname);
    if (one) {
      headerFetches.push(decodeURIComponent(one[1]));
      return json({ internetMessageHeaders: MAILS.find((m) => m.value.id === decodeURIComponent(one[1])).headers });
    }
    throw new Error(`unexpected ${url}`);
  };

  const store = new CodeStore();
  const got = [];
  extractCalls = 0;
  const outlook = startOutlook({ clientId: 'x', pollSeconds: 3600, onMessage: (m) => got.push({ msg: m, item: ingest(store, m, quiet) }), log: quiet });
  try {
    const end = Date.now() + 3000;
    while (got.length < MAILS.length && Date.now() < end) await new Promise((r) => setTimeout(r, 5));
    await new Promise((r) => setTimeout(r, 20)); // let the poll finish and schedule its timer, which stop() clears
  } finally {
    outlook.stop();
    global.fetch = savedFetch;
  }
  assert.equal(got.length, MAILS.length);
  assert.equal(extractCalls, MAILS.length, 'extractCode ran once per mail');

  // Headers were loaded exactly for the mails the old check (subject + "\n" + body) found a code in
  const old = MAILS.filter((m) => realExtract(`${m.value.subject || ''}\n${m.value.body.content || ''}`)).map((m) => m.value.id);
  assert.deepEqual(headerFetches.sort(), old.sort());

  // ingest() without the handed-over result decides the same for every mail
  const fresh = new CodeStore();
  for (const { msg, item } of got) {
    const { extracted, ...plain } = msg;
    assert.ok(extracted);
    const again = ingest(fresh, plain, quiet);
    assert.equal(item ? item.code : null, again ? again.code : null, msg.id);
    if (item) {
      assert.equal(item.autoSubmit, again.autoSubmit, msg.id);
      assert.equal(item.finance, again.finance, msg.id);
      assert.deepEqual(item.domains, again.domains, msg.id);
    }
  }
  const byId = Object.fromEntries(got.map(({ msg, item }) => [msg.id, item]));
  assert.equal(byId.a.code, '482913');
  assert.equal(byId.a.autoSubmit, true); // dmarc=pass, aligned
  assert.equal(byId.b.code, '551203');
  assert.equal(byId.c, null);
  assert.equal(byId.d.code, '731904');
  assert.equal(byId.d.autoSubmit, true); // Microsoft's own mail without Authentication-Results
  assert.equal(byId.e, null);
  assert.equal(byId.f.autoSubmit, false); // junk
  assert.equal(byId.g.autoSubmit, false); // dmarc=fail
});

test('ingest: a handed-over extraction is used only for exactly the same text', () => {
  const msg = { source: 'gmail', from: 'a@example.com', subject: 'S', text: 'Your code is 123456', authResults: [] };
  const store = new CodeStore();
  extractCalls = 0;
  const item = ingest(store, { ...msg, extracted: { text: 'S\nYour code is 123456', found: { code: '654321', confidence: 1, kind: 'digits' } } }, quiet);
  assert.equal(item.code, '654321');
  assert.equal(extractCalls, 0);
  const other = ingest(new CodeStore(), { ...msg, extracted: { text: 'something else', found: null } }, quiet);
  assert.equal(other.code, '123456');
  assert.equal(extractCalls, 1);
});

// ------------------------------------------------------------------------------------- polls against fake Graph

const { FakeGraph } = require('../bench/fake-graph');
const { t } = require('../src/i18n');

const wait = (ms) => new Promise((r) => setTimeout(r, ms));
async function until(check, ms = 3000) {
  const end = Date.now() + ms;
  while (!check()) {
    if (Date.now() > end) throw new Error('timed out');
    await wait(2);
  }
}
/** Waits until Graph has had nothing in flight for a moment, i.e. the poll is over. */
async function settled(graph) {
  for (;;) {
    await until(() => graph.inflight === 0);
    const n = graph.requests.length;
    await wait(20);
    if (graph.inflight === 0 && graph.requests.length === n) return;
  }
}
const selectOf = (r) => new URL(r.url).searchParams.get('$select');
const filterOf = (r) => new URL(r.url).searchParams.get('$filter');
const iso = (ms) => new Date(ms).toISOString().replace(/\.\d+Z$/, 'Z');

/** Runs fn with a fake Graph as global fetch and an Outlook source whose every nudge starts a poll at once. */
async function withGraph(fn, { pollSeconds = 3600, fetch } = {}) {
  const graph = new FakeGraph();
  const savedFetch = global.fetch;
  global.fetch = fetch ? fetch(graph) : graph.fetch;
  const got = [];
  const warnings = [];
  const log = { ...quiet, warn: (...a) => warnings.push(a.join(' ')) };
  let outlook = null;
  const start = () =>
    (outlook = startOutlook({ clientId: 'x', pollSeconds, burst: { seconds: 0, intervalSeconds: 3600 }, onMessage: (m) => got.push(m), log }));
  try {
    await fn({ graph, got, warnings, start: () => start() });
  } finally {
    if (outlook) outlook.stop();
    await wait(5);
    global.fetch = savedFetch;
  }
}

test('outlook: bodies of mails already handed on are not loaded again, only new ones', async () => {
  await withGraph(async ({ graph, got, start }) => {
    const now = Date.now();
    for (let i = 0; i < 3; i++) graph.add('inbox', { id: `old${i}`, from: 'news@shop.example', subject: `News ${i}`, body: 'x'.repeat(20_000), receivedDateTime: iso(now - 30_000 + i * 1000) });
    graph.add('junkemail', { id: 'junk0', from: 'spam@spam.example', subject: 'Spam', body: 'y'.repeat(5000), receivedDateTime: iso(now - 20_000) });
    const outlook = start();
    await until(() => got.length === 4);
    await settled(graph);
    // First poll: nothing seen yet, so one request per folder with the bodies, as before
    assert.deepEqual(graph.requests.map((r) => [r.kind, selectOf(r)]), [
      ['list', 'id,from,subject,body,receivedDateTime'],
      ['list', 'id,from,subject,body,receivedDateTime'],
    ]);
    assert.ok(graph.requests.every((r) => r.prefer === 'outlook.body-content-type="text"'));
    assert.deepEqual(got.map((m) => [m.id, m.spam]), [['junk0', true], ['old0', false], ['old1', false], ['old2', false]]);

    // Nothing new: only ids and dates, a few hundred bytes
    graph.resetCounters();
    outlook.nudge();
    await settled(graph);
    assert.deepEqual(graph.requests.map((r) => [r.kind, selectOf(r)]), [
      ['list', 'id,receivedDateTime'],
      ['list', 'id,receivedDateTime'],
    ]);
    assert.ok(graph.bytesSent < 2000, `${graph.bytesSent} bytes`);
    assert.equal(got.length, 4);

    // One new code mail: its folder is listed again from its date, with the body; headers for it alone
    graph.resetCounters();
    const fresh = graph.add('inbox', {
      id: 'new1',
      from: 'noreply@example.com',
      name: 'Example',
      subject: 'Your code',
      body: 'Your verification code is 482913.',
      receivedDateTime: iso(now),
      headers: [{ name: 'Authentication-Results', value: AR_PASS }],
    });
    outlook.nudge();
    await until(() => got.length === 5);
    await settled(graph);
    const kinds = graph.requests.map((r) => r.kind);
    assert.deepEqual(kinds.sort(), ['headers', 'list', 'list', 'list']);
    const bodies = graph.requests.filter((r) => selectOf(r) === 'id,from,subject,body,receivedDateTime');
    assert.equal(bodies.length, 1);
    assert.match(bodies[0].url, /mailFolders\/inbox\//);
    assert.equal(filterOf(bodies[0]), `receivedDateTime ge ${new Date(fresh.value.receivedDateTime).toISOString()}`);
    assert.ok(graph.bytesSent < 5000, `${graph.bytesSent} bytes`);
    const m = got[4];
    assert.deepEqual(
      { id: m.id, from: m.from, fromName: m.fromName, subject: m.subject, text: m.text, spam: m.spam, authResults: m.authResults, receivedAt: m.receivedAt },
      { id: 'new1', from: 'noreply@example.com', fromName: 'Example', subject: 'Your code', text: 'Your verification code is 482913.', spam: false, authResults: [AR_PASS], receivedAt: Date.parse(fresh.value.receivedDateTime) }
    );
    assert.equal(m.extracted.found.code, '482913');
  });
});

test('outlook: an unseen mail older than seen ones is still read (the second list starts at the oldest unseen)', async () => {
  await withGraph(async ({ graph, got, start }) => {
    const now = Date.now();
    graph.add('inbox', { id: 'seen', from: 'a@example.com', subject: 'Seen', body: 'one', receivedDateTime: iso(now - 5000) });
    const outlook = start();
    await until(() => got.length === 1);
    await settled(graph);
    // Moved into the inbox later, with its original (older) date
    graph.add('inbox', { id: 'moved', from: 'b@example.com', subject: 'Code 551203', body: 'Code 551203', receivedDateTime: iso(now - 9000) });
    graph.resetCounters();
    outlook.nudge();
    await until(() => got.length === 2);
    await settled(graph);
    assert.equal(got[1].id, 'moved');
    assert.equal(got.filter((m) => m.id === 'seen').length, 1, 'the seen mail is not handed on twice');
  });
});

test('outlook: Graph throttling (429 + Retry-After) pauses polling; a mail missed meanwhile comes later', async () => {
  await withGraph(async ({ graph, got, warnings, start }) => {
    graph.add('inbox', { id: 'a', from: 'a@example.com', subject: 'A', body: 'a', receivedDateTime: iso(Date.now() - 5000) });
    const outlook = start();
    await until(() => got.length === 1);
    await settled(graph);

    // The body request of a new mail is throttled: the mail is not marked seen
    graph.add('inbox', { id: 'b', from: 'b@example.com', subject: 'Code 664422', body: 'Code 664422', receivedDateTime: iso(Date.now()) });
    graph.resetCounters();
    const realFetch = graph.fetch;
    let n = 0;
    global.fetch = (url, opts) => {
      if (++n === 3) graph.throttleNext(1, { seconds: 1 }); // after the two id lists
      return realFetch(url, opts);
    };
    const t0 = Date.now();
    outlook.nudge();
    await settled(graph);
    assert.equal(got.length, 1);
    assert.equal(graph.requests.at(-1).status, 429);
    assert.deepEqual(outlook.status(), { folder: 'outlook', state: t('state.error'), error: t('outlook.throttled', { status: 429, seconds: 1 }) });
    assert.equal(warnings.length, 1);

    // Within Retry-After a nudge sends nothing
    const before = graph.requests.length;
    outlook.nudge();
    await settled(graph);
    assert.equal(graph.requests.length, before);

    await wait(Math.max(0, t0 + 1050 - Date.now()));
    outlook.nudge();
    await until(() => got.length === 2);
    assert.equal(got[1].id, 'b');
    await settled(graph);
    assert.equal(outlook.status().error, null);
  });
});

test('outlook: stop() aborts the poll in flight; nothing is handed on and no poll follows', async () => {
  await withGraph(
    async ({ graph, got, warnings, start }) => {
      graph.add('inbox', { id: 'a', from: 'a@example.com', subject: 'Code 482913', body: 'Code 482913', receivedDateTime: iso(Date.now() - 5000) });
      graph.hold();
      const outlook = start();
      await until(() => graph.inflight === 2);
      outlook.stop();
      await until(() => graph.inflight === 0, 500); // the held requests were aborted
      graph.release();
      await wait(150); // pollSeconds is 0.02: a timer that survived stop() would have polled several times
      assert.equal(got.length, 0);
      assert.equal(graph.requests.length, 0, 'no request got an answer');
      assert.deepEqual(warnings, []);
      assert.notEqual(outlook.status().state, t('state.error'));
      outlook.nudge(); // after stop() a nudge does nothing either
      await wait(30);
      assert.equal(graph.inflight, 0);
      assert.equal(graph.requests.length, 0);
    },
    { pollSeconds: 0.02 }
  );
});

test('outlook: a poll whose requests finish after stop() hands nothing on and schedules nothing', async () => {
  let calls = 0;
  await withGraph(
    async ({ graph, got, start }) => {
      graph.add('inbox', { id: 'a', from: 'a@example.com', subject: 'Code 482913', body: 'Code 482913', receivedDateTime: iso(Date.now() - 5000) });
      graph.hold();
      const outlook = start();
      await until(() => graph.inflight === 2);
      outlook.stop();
      graph.release(); // these requests ignore the abort and answer anyway
      await settled(graph);
      await wait(150);
      assert.equal(got.length, 0);
      assert.equal(calls, 2, 'only the two list requests of the stopped poll');
    },
    {
      pollSeconds: 0.02,
      // A fetch that does not honour AbortSignal
      fetch: (graph) => (url, opts) => {
        calls++;
        return graph.fetch(url, { ...opts, signal: undefined });
      },
    }
  );
});
