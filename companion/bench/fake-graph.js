'use strict';

// A stand-in for the part of Microsoft Graph src/sources/outlook.js uses, as a fetch() function. Used by
// test/outlook.test.js and the "Outlook" section of bench.js (it lives here because every .js file under test/ is
// run as a test file). It serves an in-memory mailbox the way Graph answers:
//
//   GET /me/mailFolders/{inbox|junkemail}/messages?$filter=receivedDateTime ge <iso>&$orderby=receivedDateTime desc
//       &$top=n&$select=a,b,c
//   GET /me/messages/{id}?$select=a,b,c
//
// $select is honoured (only the named fields come back, plus id and @odata.etag, as Graph does), so a test or the
// benchmark sees what a real server would have sent. It counts requests and response bytes, can add a round trip
// time and a bandwidth limit, answer with 429 + Retry-After, hold requests until released, and honours AbortSignal.
//
//   const graph = new FakeGraph({ rttMs: 30, mbit: 50 });
//   graph.add('inbox', { id: 'a', from: 'x@example.com', subject: 'Code', body: 'Your code is 123456', headers: [] });
//   global.fetch = graph.fetch;

const GRAPH = 'https://graph.microsoft.com/v1.0';

const abortError = () => Object.assign(new Error('This operation was aborted'), { name: 'AbortError', code: 20 });

class FakeGraph {
  constructor({ rttMs = 0, mbit = 0 } = {}) {
    this.rttMs = rttMs;
    this.mbit = mbit;
    this.mails = [];
    this.throttle = [];
    this.held = null;
    this.inflight = 0;
    this.resetCounters();
    this.fetch = this.fetch.bind(this);
  }

  resetCounters() {
    this.requests = [];
    this.bytesSent = 0;
    this.lastResponseAt = 0;
  }

  /** Adds a message. receivedDateTime defaults to now; body is plain text (outlook.body-content-type="text"). */
  add(folder, { id, from, name = 'Sender', subject = '', body = '', receivedDateTime, headers = [] }) {
    const mail = {
      folder,
      headers,
      value: {
        id,
        receivedDateTime: receivedDateTime || new Date().toISOString().replace(/\.\d+Z$/, 'Z'),
        subject,
        from: { emailAddress: { name, address: from } },
        body: { contentType: 'text', content: body },
      },
    };
    this.mails.push(mail);
    return mail;
  }

  remove(id) {
    this.mails = this.mails.filter((m) => m.value.id !== id);
  }

  /** The next n requests are answered with status (429 or 503) and Retry-After: seconds. */
  throttleNext(n = 1, { status = 429, seconds = 7 } = {}) {
    for (let i = 0; i < n; i++) this.throttle.push({ status, seconds });
  }

  /** Requests wait until release() (or until their signal aborts). */
  hold() {
    if (!this.held) this.held = { waiters: [] };
  }

  release() {
    const held = this.held;
    this.held = null;
    if (held) for (const w of held.waiters) w();
  }

  answer(url) {
    const u = new URL(url);
    const q = u.searchParams;
    const select = (q.get('$select') || '').split(',').filter(Boolean);
    const project = (m) => {
      const out = { '@odata.etag': `W/"CQAAABYAAAD${m.value.id}"`, id: m.value.id };
      for (const f of select) {
        if (f === 'internetMessageHeaders') out[f] = m.headers;
        else if (f in m.value) out[f] = m.value[f];
      }
      return out;
    };
    const list = /^\/v1\.0\/me\/mailFolders\/([^/]+)\/messages$/.exec(u.pathname);
    if (list) {
      let rows = this.mails.filter((m) => m.folder === list[1]);
      const filter = q.get('$filter');
      if (filter) {
        const ge = /^receivedDateTime ge (\S+)$/.exec(filter);
        if (!ge) return { status: 400, body: { error: { code: 'BadRequest', message: `unsupported $filter ${filter}` } } };
        rows = rows.filter((m) => Date.parse(m.value.receivedDateTime) >= Date.parse(ge[1]));
      }
      if (q.get('$orderby') === 'receivedDateTime desc') rows.sort((a, b) => Date.parse(b.value.receivedDateTime) - Date.parse(a.value.receivedDateTime));
      rows = rows.slice(0, Number(q.get('$top')) || 10);
      return { status: 200, kind: 'list', body: { '@odata.context': `${GRAPH}/$metadata#users('me')/mailFolders('${list[1]}')/messages(${select.join(',')})`, value: rows.map(project) } };
    }
    const one = /^\/v1\.0\/me\/messages\/([^/]+)$/.exec(u.pathname);
    if (one) {
      const id = decodeURIComponent(one[1]);
      const m = this.mails.find((x) => x.value.id === id);
      if (!m) return { status: 404, body: { error: { code: 'ErrorItemNotFound', message: 'The specified object was not found in the store.' } } };
      return { status: 200, kind: select.includes('internetMessageHeaders') ? 'headers' : 'message', body: { '@odata.context': `${GRAPH}/$metadata#users('me')/messages(${select.join(',')})/$entity`, ...project(m) } };
    }
    return { status: 400, body: { error: { code: 'BadRequest', message: `unexpected ${u.pathname}` } } };
  }

  async fetch(url, { headers = {}, signal } = {}) {
    if (signal && signal.aborted) throw abortError();
    this.inflight++;
    try {
      const wait = (ms) =>
        new Promise((resolve, reject) => {
          if (signal && signal.aborted) return reject(abortError());
          const done = () => {
            if (signal) signal.removeEventListener('abort', onAbort);
            resolve();
          };
          const onAbort = () => {
            clearTimeout(timer);
            if (this.held) this.held.waiters = this.held.waiters.filter((w) => w !== done);
            reject(abortError());
          };
          const timer = ms === null ? null : setTimeout(done, ms);
          if (ms === null) this.held.waiters.push(done);
          if (signal) signal.addEventListener('abort', onAbort, { once: true });
        });
      if (this.held) await wait(null);

      const throttled = this.throttle.shift();
      const a = throttled
        ? { status: throttled.status, kind: 'throttled', retryAfter: throttled.seconds, body: { error: { code: 'ApplicationThrottled', message: 'Application is over its MailboxConcurrency limit.' } } }
        : this.answer(url);
      const text = JSON.stringify(a.body);
      const bytes = Buffer.byteLength(text);
      this.requests.push({ url, kind: a.kind || 'error', status: a.status, bytes, prefer: headers.prefer || null });
      this.bytesSent += bytes;
      // One round trip, then the body at the given bandwidth
      const ms = this.rttMs + (this.mbit ? (bytes * 8) / (this.mbit * 1e3) : 0);
      if (ms > 0) await wait(ms);
      this.lastResponseAt = performance.now();
      const h = { 'content-type': 'application/json' };
      if (a.retryAfter) h['retry-after'] = String(a.retryAfter);
      return new Response(text, { status: a.status, headers: h });
    } finally {
      this.inflight--;
    }
  }
}

module.exports = { FakeGraph, GRAPH };
