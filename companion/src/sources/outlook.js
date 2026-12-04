'use strict';

const { PublicClientApplication } = require('@azure/msal-node');
const { PersistenceCachePlugin } = require('@azure/msal-node-extensions');
const { persistence } = require('../secrets');
const { extractCode } = require('../extract');
const { messageText } = require('../ingest');
const { t } = require('../i18n');

// Persönliches Microsoft-Konto (outlook.com / hotmail / live): nur über OAuth + Microsoft Graph.
// IMAP mit Passwort ist dort seit 2026 abgeschaltet.
const AUTHORITY = 'https://login.microsoftonline.com/consumers';
const SCOPES = ['https://graph.microsoft.com/Mail.Read', 'offline_access'];
const GRAPH = 'https://graph.microsoft.com/v1.0';

async function createApp(clientId) {
  const cachePlugin = new PersistenceCachePlugin(await persistence('msal-cache.bin'));
  return new PublicClientApplication({ auth: { clientId, authority: AUTHORITY }, cache: { cachePlugin } });
}

/** Einmalige Anmeldung (im Setup): Code auf microsoft.com/devicelogin eingeben. */
async function loginInteractive(clientId, log = console) {
  const app = await createApp(clientId);
  const res = await app.acquireTokenByDeviceCode({
    scopes: SCOPES,
    deviceCodeCallback: (r) => log.info('\n' + r.message + '\n'),
  });
  return res.account && res.account.username;
}

async function getToken(app) {
  const accounts = await app.getTokenCache().getAllAccounts();
  if (!accounts.length) throw Object.assign(new Error(t('outlook.notSignedIn')), { needsLogin: true });
  const res = await app.acquireTokenSilent({ account: accounts[0], scopes: SCOPES });
  return res.accessToken;
}

function headerList(msg, name) {
  return (msg.internetMessageHeaders || []).filter((h) => h.name.toLowerCase() === name).map((h) => h.value);
}

/**
 * Fragt Posteingang + Junk-E-Mail regelmäßig ab. Nach einem "Nudge" (Code-Feld im Browser geöffnet)
 * für kurze Zeit alle paar Sekunden.
 *
 * Each poll first lists only id and receivedDateTime of the newest mails (a few hundred bytes); bodies are loaded only
 * when a mail in the list has not been seen yet, with a second list request that starts at the oldest unseen mail.
 * The bodies of mails already handed on are not loaded again on every poll. The first poll, with nothing seen yet,
 * lists the bodies at once.
 */
function startOutlook({ clientId, pollSeconds = 20, burst = { seconds: 120, intervalSeconds: 3 }, onMessage, log = console }) {
  let app = null;
  let timer = null;
  let burstUntil = 0;
  let since = new Date(Date.now() - 10 * 60 * 1000);
  const seen = new Set();
  let state = t('state.starting');
  let lastError = null;
  let running = false;
  let backoffUntil = 0;
  let stopped = false;
  let current = null; // AbortController of the poll in flight; stop() aborts it

  /** GET on Graph. 429/503 set the back-off from Retry-After and throw, as every other error status does. */
  async function graphGet(token, url, signal, headers = {}) {
    const res = await fetch(url, { headers: { authorization: `Bearer ${token}`, ...headers }, signal });
    if (res.status === 429 || res.status === 503) {
      const wait = Number(res.headers.get('retry-after')) || 30;
      backoffUntil = Date.now() + wait * 1000;
      throw new Error(t('outlook.throttled', { status: res.status, seconds: wait }));
    }
    if (!res.ok) throw new Error(`Graph ${res.status}: ${(await res.text()).slice(0, 200)}`);
    return res.json();
  }

  const listUrl = (folder, from, select) => {
    const filter = encodeURIComponent(`receivedDateTime ge ${from.toISOString()}`);
    return `${GRAPH}/me/mailFolders/${folder}/messages?$filter=${filter}&$orderby=receivedDateTime desc&$top=15&$select=${select}`;
  };

  /** The mails of a folder this instance has not handed on yet, newest first, with from, subject and body. */
  async function pollFolder(token, folder, signal) {
    let from = since;
    // With nothing seen yet (first poll) every mail is new: one request with the bodies, as the ids would not help
    if (seen.size) {
      const ids = (await graphGet(token, listUrl(folder, since, 'id,receivedDateTime'), signal)).value || [];
      const unseen = ids.filter((m) => !seen.has(m.id));
      if (!unseen.length) return [];
      // Unseen mails are nearly always the newest: list again from the oldest of them, now with the bodies
      const oldest = Math.min(...unseen.map((m) => Date.parse(m.receivedDateTime)));
      if (Number.isFinite(oldest) && oldest > since.getTime()) from = new Date(oldest);
    }
    const data = await graphGet(token, listUrl(folder, from, 'id,from,subject,body,receivedDateTime'), signal, {
      prefer: 'outlook.body-content-type="text"',
    });
    return (data.value || []).filter((m) => !seen.has(m.id)).map((m) => ({ ...m, _folder: folder }));
  }

  async function poll() {
    if (stopped || running || Date.now() < backoffUntil) return;
    running = true;
    const ctl = new AbortController();
    const { signal } = ctl;
    current = ctl;
    try {
      if (!app) app = await createApp(clientId);
      const token = await getToken(app);
      if (signal.aborted) return;
      const pollStart = new Date(Date.now() - 60_000); // 1 Min. Überlappung gegen Uhr-Versatz
      const msgs = (await Promise.all(['inbox', 'junkemail'].map((f) => pollFolder(token, f, signal)))).flat();
      for (const m of msgs.reverse()) {
        if (signal.aborted) return;
        if (seen.has(m.id)) continue;
        seen.add(m.id);
        const from = m.from && m.from.emailAddress;
        const msg = {
          source: 'outlook',
          id: m.id,
          from: from ? from.address : '',
          fromName: from ? from.name : '',
          subject: m.subject || '',
          text: (m.body && m.body.content) || '',
          receivedAt: Date.parse(m.receivedDateTime) || Date.now(),
          authResults: [],
          spam: m._folder === 'junkemail',
        };
        // Kopfzeilen (für die Absender-Echtheitsprüfung) nur für Mails holen, in denen überhaupt ein Code steckt.
        // ingest() reuses this result instead of searching the same text a second time.
        const text = messageText(msg);
        const found = extractCode(text);
        msg.extracted = { text, found };
        if (found) {
          try {
            const r = await fetch(`${GRAPH}/me/messages/${encodeURIComponent(m.id)}?$select=internetMessageHeaders`, {
              headers: { authorization: `Bearer ${token}` },
              signal,
            });
            if (r.status === 429 || r.status === 503) backoffUntil = Date.now() + (Number(r.headers.get('retry-after')) || 30) * 1000;
            if (r.ok) m.internetMessageHeaders = (await r.json()).internetMessageHeaders;
          } catch (e) {
            if (!signal.aborted) log.warn(t('outlook.headersError'), e.message);
          }
          if (signal.aborted) return;
        }
        msg.authResults = headerList(m, 'authentication-results');
        onMessage(msg);
      }
      if (seen.size > 1000) seen.clear();
      since = pollStart < since ? since : pollStart;
      state = t(Date.now() < burstUntil ? 'state.fast' : 'state.ready');
      lastError = null;
    } catch (e) {
      if (signal.aborted) return; // stop(): not an error
      lastError = e.needsLogin || e.errorCode === 'invalid_grant' || e.name === 'InteractionRequiredAuthError'
        ? t('outlook.loginExpired')
        : e.message;
      state = t('state.error');
      log.warn('[outlook]', lastError);
    } finally {
      running = false;
      if (current === ctl) current = null;
    }
  }

  function schedule() {
    if (stopped) return;
    clearTimeout(timer);
    const fast = Date.now() < burstUntil;
    timer = setTimeout(async () => {
      await poll();
      schedule();
    }, (fast ? burst.intervalSeconds : pollSeconds) * 1000);
  }

  poll().then(schedule);

  return {
    nudge: () => {
      if (stopped) return;
      const wasFast = Date.now() < burstUntil;
      burstUntil = Date.now() + burst.seconds * 1000;
      if (!wasFast) poll().then(schedule);
    },
    status: () => ({ folder: 'outlook', state, error: lastError }),
    // Ends the poll in flight (its requests are aborted, nothing more is handed on) and no poll is scheduled again
    stop: () => {
      stopped = true;
      clearTimeout(timer);
      timer = null;
      if (current) current.abort();
    },
  };
}

module.exports = { startOutlook, loginInteractive };
