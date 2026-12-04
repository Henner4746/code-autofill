'use strict';

// Fetches new mail directly from Gmail (Gmail API) and Outlook.com (Microsoft Graph), without a server.
// Returns messages in the shape lib/pipeline.js expects. Runs in the service worker (self.CAMail) and under
// Node (tests); `api` is a small wrapper around fetch with a token (see makeApi).

(function (root) {
  const GMAIL = 'https://gmail.googleapis.com/gmail/v1/users/me';
  const GRAPH = 'https://graph.microsoft.com/v1.0/me';

  class HttpError extends Error {
    constructor(status, body) {
      super(`HTTP ${status}${body ? ': ' + String(body).slice(0, 200) : ''}`);
      this.status = status;
    }
  }

  /** fetch with a bearer token; throws HttpError with the status (401 -> renew the token, 404 -> history too old ...) */
  function makeApi(token, fetchImpl = root.fetch.bind(root), extraHeaders = {}) {
    return {
      async get(url) {
        const res = await fetchImpl(url, { headers: { authorization: `Bearer ${token}`, ...extraHeaders } });
        if (!res.ok) throw new HttpError(res.status, await res.text().catch(() => ''));
        return res.json();
      },
    };
  }

  // ------------------------------------------------------------------ text helpers

  function b64urlToUtf8(data) {
    if (!data) return '';
    const b64 = data.replace(/-/g, '+').replace(/_/g, '/');
    const bin = root.atob(b64 + '='.repeat((4 - (b64.length % 4)) % 4));
    const bytes = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
    return new TextDecoder('utf-8').decode(bytes);
  }

  const ENTITIES = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'", nbsp: ' ', auml: 'ä', ouml: 'ö', uuml: 'ü', Auml: 'Ä', Ouml: 'Ö', Uuml: 'Ü', szlig: 'ß' };

  function htmlToText(html) {
    return String(html || '')
      .replace(/<(script|style|head)[^>]*>[\s\S]*?<\/\1>/gi, ' ')
      .replace(/<br\s*\/?>/gi, '\n')
      .replace(/<\/(p|div|tr|li|h[1-6]|table)>/gi, '\n')
      .replace(/<[^>]+>/g, ' ')
      .replace(/&(#x?[0-9a-f]+|[a-z]+);/gi, (m, e) => {
        if (e[0] === '#') {
          const n = e[1] === 'x' || e[1] === 'X' ? parseInt(e.slice(2), 16) : parseInt(e.slice(1), 10);
          return Number.isFinite(n) ? String.fromCodePoint(n) : m;
        }
        return ENTITIES[e] ?? m;
      })
      .replace(/[ \t ]+/g, ' ')
      .replace(/\n\s*\n+/g, '\n')
      .trim();
  }

  /** "Name <a@b.de>" -> { name, address } */
  function parseAddress(v) {
    const s = String(v || '').trim();
    const m = /^(.*?)<([^>]+)>\s*$/.exec(s);
    if (m) return { name: m[1].trim().replace(/^"|"$/g, ''), address: m[2].trim().toLowerCase() };
    return { name: '', address: s.toLowerCase() };
  }

  // ------------------------------------------------------------------ Gmail

  function gmailBody(payload) {
    let plain = '';
    let html = '';
    (function walk(p) {
      if (!p) return;
      const mime = (p.mimeType || '').toLowerCase();
      if (p.body && p.body.data && !(p.filename && p.filename.length)) {
        if (mime === 'text/plain' && !plain) plain = b64urlToUtf8(p.body.data);
        else if (mime === 'text/html' && !html) html = b64urlToUtf8(p.body.data);
      }
      (p.parts || []).forEach(walk);
    })(payload);
    return plain || htmlToText(html);
  }

  /** Gmail message (format=full) -> mail for the pipeline */
  function parseGmailMessage(m) {
    const headers = (m.payload && m.payload.headers) || [];
    const get = (n) => headers.filter((h) => h.name.toLowerCase() === n).map((h) => h.value);
    const from = parseAddress(get('from')[0]);
    const labels = m.labelIds || [];
    return {
      source: 'gmail',
      id: m.id,
      from: from.address,
      fromName: from.name,
      subject: get('subject')[0] || '',
      text: gmailBody(m.payload) || m.snippet || '',
      receivedAt: Number(m.internalDate) || Date.now(),
      authResults: get('authentication-results'), // order as in the header: topmost first
      spam: labels.includes('SPAM'),
      skip: labels.includes('SENT') || labels.includes('DRAFT'),
    };
  }

  async function gmailProfile(api) {
    return api.get(`${GMAIL}/profile`); // { emailAddress, historyId, ... }
  }

  /**
   * IDs of new messages since the last poll. `state` = { historyId } is updated.
   * Without a historyId, or with an expired one: falls back to messages.list with after:EPOCH (spam included).
   */
  async function gmailNewIds(api, state, sinceMs) {
    if (state.historyId) {
      try {
        const url = `${GMAIL}/history?startHistoryId=${encodeURIComponent(state.historyId)}&historyTypes=messageAdded`;
        const r = await api.get(url);
        if (r.historyId) state.historyId = r.historyId;
        const ids = [];
        for (const h of r.history || []) {
          for (const a of h.messagesAdded || []) {
            const l = (a.message && a.message.labelIds) || [];
            if (l.includes('SENT') || l.includes('DRAFT')) continue;
            if (!ids.includes(a.message.id)) ids.push(a.message.id);
          }
        }
        return ids;
      } catch (e) {
        if (e.status !== 404) throw e; // 404 = history too old -> start over
      }
    }
    const after = Math.floor(sinceMs / 1000);
    const list = await api.get(`${GMAIL}/messages?q=${encodeURIComponent(`after:${after}`)}&includeSpamTrash=true&maxResults=20`);
    const prof = await gmailProfile(api);
    state.historyId = prof.historyId;
    return (list.messages || []).map((m) => m.id);
  }

  async function gmailMessage(api, id) {
    return parseGmailMessage(await api.get(`${GMAIL}/messages/${encodeURIComponent(id)}?format=full`));
  }

  // ------------------------------------------------------------------ Outlook.com (Graph)

  function parseGraphMessage(m, folder) {
    const addr = (m.from && m.from.emailAddress) || {};
    let text = (m.body && m.body.content) || m.bodyPreview || '';
    if (m.body && String(m.body.contentType).toLowerCase() === 'html') text = htmlToText(text);
    return {
      source: 'outlook',
      id: m.id,
      from: String(addr.address || '').toLowerCase(),
      fromName: addr.name || '',
      subject: m.subject || '',
      text,
      receivedAt: Date.parse(m.receivedDateTime) || Date.now(),
      authResults: null, // fetched only when needed (graphAuthResults)
      spam: folder === 'junkemail',
    };
  }

  /** New mail from Inbox and Junk Email since `sinceMs` */
  async function graphNewMessages(api, sinceMs) {
    const since = new Date(sinceMs).toISOString();
    const out = [];
    for (const folder of ['inbox', 'junkemail']) {
      const url =
        `${GRAPH}/mailFolders/${folder}/messages?$filter=${encodeURIComponent(`receivedDateTime ge ${since}`)}` +
        `&$orderby=${encodeURIComponent('receivedDateTime desc')}&$top=10&$select=id,subject,from,receivedDateTime,body`;
      const r = await api.get(url);
      for (const m of r.value || []) out.push(parseGraphMessage(m, folder));
    }
    return out;
  }

  async function graphAuthResults(api, id) {
    const r = await api.get(`${GRAPH}/messages/${encodeURIComponent(id)}?$select=internetMessageHeaders`);
    return (r.internetMessageHeaders || []).filter((h) => h.name.toLowerCase() === 'authentication-results').map((h) => h.value);
  }

  async function graphProfile(api) {
    return api.get(`${GRAPH}?$select=mail,userPrincipalName`);
  }

  const api = {
    HttpError, makeApi, b64urlToUtf8, htmlToText, parseAddress,
    parseGmailMessage, gmailProfile, gmailNewIds, gmailMessage,
    parseGraphMessage, graphNewMessages, graphAuthResults, graphProfile,
    GRAPH_TEXT_HEADERS: { prefer: 'outlook.body-content-type="text"' },
  };
  root.CAMail = api;
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
})(typeof self !== 'undefined' ? self : globalThis);
