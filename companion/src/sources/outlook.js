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

  async function pollFolder(token, folder) {
    const filter = encodeURIComponent(`receivedDateTime ge ${since.toISOString()}`);
    const select = 'id,from,subject,body,receivedDateTime';
    const url = `${GRAPH}/me/mailFolders/${folder}/messages?$filter=${filter}&$orderby=receivedDateTime desc&$top=15&$select=${select}`;
    const res = await fetch(url, {
      headers: { authorization: `Bearer ${token}`, prefer: 'outlook.body-content-type="text"' },
    });
    if (res.status === 429 || res.status === 503) {
      const wait = Number(res.headers.get('retry-after')) || 30;
      backoffUntil = Date.now() + wait * 1000;
      throw new Error(t('outlook.throttled', { status: res.status, seconds: wait }));
    }
    if (!res.ok) throw new Error(`Graph ${res.status}: ${(await res.text()).slice(0, 200)}`);
    const data = await res.json();
    return (data.value || []).map((m) => ({ ...m, _folder: folder }));
  }

  async function poll() {
    if (running || Date.now() < backoffUntil) return;
    running = true;
    try {
      if (!app) app = await createApp(clientId);
      const token = await getToken(app);
      const pollStart = new Date(Date.now() - 60_000); // 1 Min. Überlappung gegen Uhr-Versatz
      const msgs = (await Promise.all(['inbox', 'junkemail'].map((f) => pollFolder(token, f)))).flat();
      for (const m of msgs.reverse()) {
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
            });
            if (r.ok) m.internetMessageHeaders = (await r.json()).internetMessageHeaders;
          } catch (e) {
            log.warn(t('outlook.headersError'), e.message);
          }
        }
        msg.authResults = headerList(m, 'authentication-results');
        onMessage(msg);
      }
      if (seen.size > 1000) seen.clear();
      since = pollStart < since ? since : pollStart;
      state = t(Date.now() < burstUntil ? 'state.fast' : 'state.ready');
      lastError = null;
    } catch (e) {
      lastError = e.needsLogin || e.errorCode === 'invalid_grant' || e.name === 'InteractionRequiredAuthError'
        ? t('outlook.loginExpired')
        : e.message;
      state = t('state.error');
      log.warn('[outlook]', lastError);
    } finally {
      running = false;
    }
  }

  function schedule() {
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
      const wasFast = Date.now() < burstUntil;
      burstUntil = Date.now() + burst.seconds * 1000;
      if (!wasFast) poll().then(schedule);
    },
    status: () => ({ folder: 'outlook', state, error: lastError }),
    stop: () => clearTimeout(timer),
  };
}

module.exports = { startOutlook, loginInteractive };
