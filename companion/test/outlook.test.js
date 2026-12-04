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
