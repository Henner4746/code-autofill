'use strict';

// Tests for the extension's mail polling (lib/mail.js: requests to Gmail and Graph) and, through lib/core.js, the
// core's parsing of their answers and its decisions on the mails. Run without a browser: node --test.

const test = require('node:test');
const assert = require('node:assert/strict');

const core = require('./core-node.js').loadCore();

globalThis.CACore = core; // lib/mail.js finds the core like in the service worker
const M = require('../lib/mail.js');
const P = core;

const b64url = (s) => Buffer.from(s, 'utf8').toString('base64').replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');

/** Fake fetch: URL part -> JSON response (or status code) */
function fakeFetch(routes) {
  const calls = [];
  const fn = async (url, opts) => {
    calls.push({ url, opts });
    const hit = Object.keys(routes).find((k) => url.includes(k));
    if (!hit) return { ok: false, status: 404, text: async () => 'not found', json: async () => ({}) };
    const r = routes[hit];
    if (typeof r === 'number') return { ok: false, status: r, text: async () => '', json: async () => ({}) };
    return { ok: true, status: 200, json: async () => r, text: async () => JSON.stringify(r) };
  };
  fn.calls = calls;
  return fn;
}

const MS_AUTH = 'spf=pass (sender IP is 40.107.1.1) smtp.mailfrom=accountprotection.microsoft.com; dkim=pass (signature was verified) header.d=accountprotection.microsoft.com;dmarc=pass action=none header.from=accountprotection.microsoft.com;compauth=pass reason=100';

const gmailMsg = (over = {}) => ({
  id: 'g1',
  internalDate: String(Date.now()),
  labelIds: ['INBOX'],
  snippet: '',
  payload: {
    mimeType: 'multipart/alternative',
    headers: [
      { name: 'Authentication-Results', value: 'mx.google.com; dkim=pass header.i=@accountprotection.microsoft.com; dmarc=pass (p=REJECT) header.from=accountprotection.microsoft.com' },
      { name: 'Authentication-Results', value: 'forged.example; dmarc=pass header.from=evil.example' },
      { name: 'From', value: 'Microsoft-Kontoteam <account-security-noreply@accountprotection.microsoft.com>' },
      { name: 'Subject', value: 'Sicherheitscode für das Microsoft-Konto' },
    ],
    parts: [
      { mimeType: 'text/plain', body: { data: b64url('Bitte verwenden Sie den folgenden Sicherheitscode: 482913\n\nDanke') } },
      { mimeType: 'text/html', body: { data: b64url('<p>Sicherheitscode: <b>482913</b></p>') } },
    ],
  },
  ...over,
});

test('Gmail: Nachricht wird zerlegt (Absender, Betreff, Text, Kopfzeilen in Reihenfolge)', () => {
  const m = core.parseGmail(gmailMsg());
  assert.equal(m.from, 'account-security-noreply@accountprotection.microsoft.com');
  assert.equal(m.fromName, 'Microsoft-Kontoteam');
  assert.match(m.text, /482913/);
  assert.equal(m.authResults.length, 2);
  assert.match(m.authResults[0], /^mx\.google\.com/);
  assert.equal(m.spam, false);
});

test('Gmail: nur HTML -> Text ohne Tags', () => {
  const g = gmailMsg();
  g.payload.parts = [{ mimeType: 'text/html', body: { data: b64url('<html><style>.x{}</style><p>Dein Code lautet&nbsp;<b>771045</b></p></html>') } }];
  const m = core.parseGmail(g);
  assert.equal(m.text, 'Dein Code lautet 771045');
});

test('Gmail: erster Abruf per Liste (after:), danach per History', async () => {
  const fetch = fakeFetch({
    '/messages?q=': { messages: [{ id: 'a' }, { id: 'b' }] },
    '/profile': { emailAddress: 'x@gmail.com', historyId: '100' },
    '/history?startHistoryId=100': {
      historyId: '105',
      history: [
        { messagesAdded: [{ message: { id: 'c', labelIds: ['INBOX'] } }] },
        { messagesAdded: [{ message: { id: 'd', labelIds: ['SENT'] } }] },
        { messagesAdded: [{ message: { id: 'e', labelIds: ['SPAM'] } }] },
      ],
    },
  });
  const api = M.makeApi('tok', fetch);
  const state = { historyId: null };
  assert.deepEqual(await M.gmailNewIds(api, state, Date.now() - 300_000), ['a', 'b']);
  assert.match(fetch.calls[0].url, /includeSpamTrash=true/);
  assert.match(decodeURIComponent(fetch.calls[0].url), /after:\d+/);
  assert.equal(state.historyId, '100');
  assert.deepEqual(await M.gmailNewIds(api, state, Date.now()), ['c', 'e']);
  assert.equal(state.historyId, '105');
  assert.equal(fetch.calls[0].opts.headers.authorization, 'Bearer tok');
});

test('Gmail: History zu alt (404) -> Rückgriff auf Liste', async () => {
  const fetch = fakeFetch({
    '/history?': 404,
    '/messages?q=': { messages: [{ id: 'z' }] },
    '/profile': { historyId: '200' },
  });
  const state = { historyId: '1' };
  assert.deepEqual(await M.gmailNewIds(M.makeApi('t', fetch), state, Date.now()), ['z']);
  assert.equal(state.historyId, '200');
});

test('Graph: Posteingang + Junk, Junk gilt als Spam, Filter auf receivedDateTime', async () => {
  const fetch = fakeFetch({
    '/mailFolders/inbox/messages': { value: [{ id: 'o1', subject: 'Ihr Code', receivedDateTime: new Date().toISOString(), from: { emailAddress: { name: 'Contoso', address: 'NoReply@Contoso.com' } }, body: { contentType: 'text', content: 'Code: 305118' } }] },
    '/mailFolders/junkemail/messages': { value: [{ id: 'o2', subject: 'x', receivedDateTime: new Date().toISOString(), from: { emailAddress: { address: 'a@b.de' } }, body: { contentType: 'html', content: '<p>Code <b>111222</b></p>' } }] },
  });
  const msgs = await M.graphNewMessages(M.makeApi('t', fetch, M.GRAPH_TEXT_HEADERS), Date.now() - 60_000);
  assert.equal(msgs.length, 2);
  assert.equal(msgs[0].from, 'noreply@contoso.com');
  assert.equal(msgs[0].spam, false);
  assert.equal(msgs[1].spam, true);
  assert.equal(msgs[1].text, 'Code 111222');
  assert.match(decodeURIComponent(fetch.calls[0].url), /receivedDateTime ge \d{4}-/);
  assert.equal(fetch.calls[0].opts.headers.prefer, 'outlook.body-content-type="text"');
});

test('Graph: Authentication-Results aus internetMessageHeaders', async () => {
  const fetch = fakeFetch({ '/messages/o1?$select=internetMessageHeaders': { internetMessageHeaders: [{ name: 'Received', value: 'x' }, { name: 'Authentication-Results', value: MS_AUTH }] } });
  assert.deepEqual(await M.graphAuthResults(M.makeApi('t', fetch), 'o1'), [MS_AUTH]);
});

test('Pipeline: echte Microsoft-Mail -> automatisch absenden, Microsoft-Login-Domains', () => {
  const c = P.buildCode(core.parseGmail(gmailMsg()));
  assert.equal(c.code, '482913');
  assert.equal(c.serviceId, 'microsoft');
  assert.equal(c.autoSubmit, true);
  assert.ok(c.domains.includes('live.com') && c.domains.includes('microsoftonline.com'));
  assert.equal(c.id, 'gmail:g1');
  assert.equal(c.verified, true);
  assert.equal(c.spam, false);
  assert.ok(c.expiresAt > c.receivedAt);
});

test('Pipeline: nur ein gefälschter Header weiter unten -> kein automatisches Absenden', () => {
  const g = gmailMsg();
  g.payload.headers = g.payload.headers.filter((h) => h.name !== 'Authentication-Results');
  g.payload.headers.unshift({ name: 'Authentication-Results', value: 'mx.google.com; dmarc=fail header.from=accountprotection.microsoft.com' });
  g.payload.headers.push({ name: 'Authentication-Results', value: 'x; dmarc=pass header.from=accountprotection.microsoft.com' });
  assert.equal(P.buildCode(core.parseGmail(g)).autoSubmit, false);
});

test('Pipeline: Spam -> kein automatisches Absenden', () => {
  const c = P.buildCode(core.parseGmail(gmailMsg({ labelIds: ['SPAM'] })));
  assert.equal(c.code, '482913');
  assert.equal(c.autoSubmit, false);
  assert.equal(c.spam, true); // masked in the OS notification
  assert.equal(c.verified, false);
});

test('Pipeline: TAN/Überweisung -> kein automatisches Absenden', () => {
  const msg = { source: 'outlook', id: 't1', from: 'noreply@meinebank.de', subject: 'Ihre TAN', text: 'Ihre TAN für die Überweisung: 135790', receivedAt: Date.now(), authResults: ['x; dmarc=pass header.from=meinebank.de'] };
  const c = P.buildCode(msg);
  assert.equal(c.code, '135790');
  assert.equal(c.autoSubmit, false);
});

test('Pipeline: Finanzdienst (PayPal) -> nie automatisch', () => {
  const msg = { source: 'gmail', id: 'p1', from: 'service@paypal.de', subject: 'Sicherheitscode', text: 'Ihr PayPal-Sicherheitscode: 445566', receivedAt: Date.now(), authResults: ['mx.google.com; dmarc=pass header.from=paypal.de'] };
  const c = P.buildCode(msg);
  assert.equal(c.serviceId, 'paypal');
  assert.equal(c.autoSubmit, false);
});

test('Pipeline: unbekannter Absender -> Absenderdomain (registrierbar) als Login-Domain', () => {
  const msg = { source: 'outlook', id: 'u1', from: 'noreply@login.meinshop.co.uk', subject: 'Code', text: 'Dein Bestätigungscode: 246810', receivedAt: Date.now(), authResults: ['x; dkim=pass header.d=mail.meinshop.co.uk'] };
  const c = P.buildCode(msg);
  assert.deepEqual(c.domains, ['meinshop.co.uk']);
  assert.equal(c.autoSubmit, true);
});

test('Pipeline: Outlook-interne Microsoft-Mail ohne Kopfzeile gilt als echt', () => {
  const msg = { source: 'outlook', id: 'm1', from: 'account-security-noreply@accountprotection.microsoft.com', subject: 'Microsoft-Kontosicherheitscode', text: 'Sicherheitscode: 739204', receivedAt: Date.now(), authResults: [] };
  assert.equal(P.buildCode(msg).autoSubmit, true);
});

test('Pipeline: Freemailer-Absender -> keine Domains, nur Vorschlag', () => {
  const msg = { source: 'gmail', id: 'f1', from: 'freund@gmail.com', subject: 'Code', text: 'Hier dein Code: 112233', receivedAt: Date.now(), authResults: ['mx.google.com; dmarc=pass header.from=gmail.com'] };
  const c = P.buildCode(msg);
  assert.deepEqual(c.domains, []);
  assert.equal(c.autoSubmit, false);
});

test('registrable: zweistufige Endungen und private Endungen', () => {
  assert.equal(P.registrable('login.live.com'), 'live.com');
  assert.equal(P.registrable('a.b.example.co.uk'), 'example.co.uk');
  assert.equal(P.registrable('user.github.io'), 'user.github.io');
  assert.equal(P.registrable('x@mail.example.com.br'), 'example.com.br');
  assert.equal(P.registrable('127.0.0.1'), null);
});

test('base64url mit Umlauten', () => {
  const g = gmailMsg();
  g.payload.parts = [{ mimeType: 'text/plain', body: { data: b64url('Bestätigungscode – äöü') } }];
  assert.equal(core.parseGmail(g).text, 'Bestätigungscode – äöü');
});

test('Gmail: gesendete Mails und Entwürfe werden übersprungen', () => {
  assert.equal(core.parseGmail(gmailMsg()).skip, false);
  assert.equal(core.parseGmail(gmailMsg({ labelIds: ['SENT'] })).skip, true);
  assert.equal(core.parseGmail(gmailMsg({ labelIds: ['DRAFT'] })).skip, true);
});
