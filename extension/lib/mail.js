'use strict';

// Fetches new mail directly from Gmail (Gmail API) and Outlook.com (Microsoft Graph), without a server.
// Returns messages as codehop-core parses them (lib/core.js). Runs in the service worker (self.CAMail) and under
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

  // Parsing the answers (bodies, HTML to text, addresses, Authentication-Results, history pages) is codehop-core's,
  // through lib/core.js; this file only makes the requests.
  function core() {
    const c = root.CACore;
    if (!c) throw new Error('lib/core.js not loaded');
    return c;
  }

  // ------------------------------------------------------------------ Gmail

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
        const r = core().gmailHistory(await api.get(url));
        if (r.historyId) state.historyId = r.historyId;
        return r.ids; // without sent mail and drafts, no duplicates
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
    return core().parseGmail(await api.get(`${GMAIL}/messages/${encodeURIComponent(id)}?format=full`));
  }

  // ------------------------------------------------------------------ Outlook.com (Graph)

  /** New mail from Inbox and Junk Email since `sinceMs` */
  async function graphNewMessages(api, sinceMs) {
    const since = new Date(sinceMs).toISOString();
    const out = [];
    for (const folder of ['inbox', 'junkemail']) {
      const url =
        `${GRAPH}/mailFolders/${folder}/messages?$filter=${encodeURIComponent(`receivedDateTime ge ${since}`)}` +
        `&$orderby=${encodeURIComponent('receivedDateTime desc')}&$top=10&$select=id,subject,from,receivedDateTime,body`;
      const r = await api.get(url);
      // authResults are fetched only for mails with a code (graphAuthResults)
      for (const m of r.value || []) out.push(core().parseGraph(m, folder === 'junkemail'));
    }
    return out;
  }

  async function graphAuthResults(api, id) {
    const r = await api.get(`${GRAPH}/messages/${encodeURIComponent(id)}?$select=internetMessageHeaders`);
    return core().authResultsFromHeaders(r.internetMessageHeaders);
  }

  async function graphProfile(api) {
    return api.get(`${GRAPH}?$select=mail,userPrincipalName`);
  }

  const api = {
    HttpError, makeApi,
    gmailProfile, gmailNewIds, gmailMessage,
    graphNewMessages, graphAuthResults, graphProfile,
    GRAPH_TEXT_HEADERS: { prefer: 'outlook.body-content-type="text"' },
  };
  root.CAMail = api;
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
})(typeof self !== 'undefined' ? self : globalThis);
