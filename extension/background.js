'use strict';

// Service worker of the extension. Two sources of codes:
//  1. Accounts signed in directly (Gmail, Outlook.com): as soon as a page shows a code field, the extension
//     polls the mailboxes every 3 seconds for 3 minutes (lib/mail.js, auth.js).
//  2. Optionally the code service on the PC (companion) over a WebSocket; it also delivers SMS codes from the phone.
// Since Chrome 116 an active WebSocket with traffic at least every 30 s keeps the service worker alive.
// Every decision (finding a code, the sender check, the service and its login domains, which page a code belongs
// to, auto-fill and auto-submit, masking, expiry, the burst's end) is codehop-core's, compiled to WebAssembly
// (wasm/, lib/core.js). This file keeps the state and talks to Chrome, the mailboxes and the companion.

importScripts('config.js', 'lib/i18n.js', 'wasm/codehop_wasm.js', 'lib/core.js', 'lib/mail.js', 'auth.js');

const Core = self.CACore;

const DEFAULTS = { port: 47823, token: '', autoSubmit: true, noAutoSubmitSites: [] };
const NO_AUTO_SUBMIT_MAX = 200; // cap for the per-site "don't auto-submit" list in storage.local
const BURST_MS = 180_000; // poll this long after a code field appeared
const BURST_INTERVAL_MS = 3_000;
const LOOKBACK_MS = 5 * 60_000; // on start, include mails from the last 5 minutes
const CODES_KEY = 'codes'; // key in chrome.storage.session

let ws = null;
let codes = []; // newest first
let connected = false;
let retry = 0;
const otpTabs = new Map(); // tabId -> Map(frameId -> documentId) of frames with a detected code field
// tabId -> { site, at } of the last automatic submit in that tab (memory only), so the popup can still
// offer "Don't auto-submit on this site" after the page has moved on
const autoSubmitted = new Map();
const AUTO_SUBMITTED_OFFER_MS = 10 * 60_000;

// The WebAssembly module is instantiated once per worker start (Core.initMs says how long it took); everything
// that decides waits for `ready`.
const coreReady = Core.init(chrome.runtime.getURL('wasm/codehop_wasm_bg.wasm'));

// Codes survive service-worker restarts: they are mirrored into chrome.storage.session, which lives in
// RAM and is cleared when the browser closes. Its access level stays at the default TRUSTED_CONTEXTS,
// so content scripts cannot read it. Nothing code-related is written to storage.local or storage.sync.
const ready = Promise.all([chrome.storage.session.get(CODES_KEY), coreReady])
  .then(([stored]) => {
    const saved = stored && Array.isArray(stored[CODES_KEY]) ? stored[CODES_KEY] : [];
    for (const c of saved) if (c && c.id && !codes.some((x) => x.id === c.id)) codes.push(c);
    codes.sort((a, b) => b.receivedAt - a.receivedAt);
    prune(true);
  })
  .catch((e) => console.warn('[state]', e && e.message));

// The settings are read from storage.local once and kept until storage.local changes (any context, see
// storage.onChanged below), so a page with a code field or a code burst does not read storage every time.
let settingsCache = null;

function dropSettings() {
  settingsCache = null;
}

async function settings() {
  if (!settingsCache) {
    const read = chrome.storage.local.get(['port', 'token', 'autoSubmit', 'noAutoSubmitSites']).then((stored) => {
      const s = { ...DEFAULTS, ...stored };
      if (!Array.isArray(s.noAutoSubmitSites)) s.noAutoSubmitSites = [];
      return s;
    });
    settingsCache = read;
    read.catch(() => {
      if (settingsCache === read) settingsCache = null;
    });
  }
  const s = await settingsCache;
  return { ...s, noAutoSubmitSites: [...s.noAutoSubmitSites] }; // callers get their own copy
}

function persist() {
  chrome.storage.session.set({ [CODES_KEY]: codes }).catch((e) => console.warn('[state]', e && e.message));
}

function alive(c, now) {
  // Expired by its own deadline, or older than 10 minutes, whichever comes first
  return Core.codeAlive(c, now);
}

/** Drop expired codes (and their notifications); `force` writes the mirror even if nothing changed */
function prune(force = false) {
  const now = Date.now();
  const gone = codes.filter((c) => !alive(c, now));
  if (gone.length) {
    codes = codes.filter((c) => alive(c, now));
    for (const c of gone) clearNotification(c.id);
    if (!codes.length) updateKeepalive();
  }
  if (gone.length || force) persist();
}

function upsert(code) {
  const all = [code, ...codes.filter((c) => c.id !== code.id)].sort((a, b) => b.receivedAt - a.receivedAt);
  for (const c of all.slice(20)) clearNotification(c.id);
  codes = all.slice(0, 20);
  persist();
  if (keepaliveOn !== true) updateKeepalive();
}

/** Mark a code used here: greyed out in the popup, no longer offered on pages, notification gone */
function markUsed(id) {
  const c = codes.find((x) => x.id === id);
  const changed = !!(c && !c.used);
  if (changed) {
    c.used = true;
    persist();
  }
  clearNotification(id);
  return changed;
}

/**
 * Tell the companion that a code it sent was used (filled in or copied here), so the phone and other
 * clients grey it out too: POST /api/codes/:id/used with the extension token. Only while the companion
 * is connected, and only for codes that came from it (the extension's own mail codes are unknown there).
 * If the request fails, the same report goes over the WebSocket as a fallback.
 */
async function reportUsed(id) {
  const c = codes.find((x) => x.id === id);
  if (!c || !c.fromCompanion || !connected || !ws || ws.readyState !== WebSocket.OPEN) return false;
  const s = await settings();
  if (!s.token) return false;
  try {
    const r = await fetch(`http://127.0.0.1:${s.port}/api/codes/${encodeURIComponent(id)}/used`, {
      method: 'POST',
      headers: { Authorization: `Bearer ${s.token}` },
      cache: 'no-store',
    });
    if (r.ok || r.status === 404) return r.ok; // 404 code_not_found: already expired there, nothing to sync
  } catch (e) {
    console.warn('[used]', e && e.message);
  }
  if (ws && ws.readyState === WebSocket.OPEN) ws.send(JSON.stringify({ type: 'used', id }));
  return false;
}

/** Codes pushed by the companion are tagged, so a later fill or copy is reported back to it */
function fromCompanion(code) {
  return code && typeof code === 'object' ? { ...code, fromCompanion: true } : code;
}

/** "Don't auto-submit on this site": store the page's registrable domain (a setting, not a code) */
async function addNoAutoSubmitSite(pageUrl) {
  const site = Core.siteOf(pageUrl);
  if (!site) return null;
  const { noAutoSubmitSites } = await settings();
  if (!noAutoSubmitSites.includes(site)) {
    await chrome.storage.local.set({ noAutoSubmitSites: [site, ...noAutoSubmitSites].slice(0, NO_AUTO_SUBMIT_MAX) });
    dropSettings(); // do not wait for storage.onChanged
  }
  return site;
}

// ------------------------------------------------------------------ optional: code service on the PC

async function connect() {
  await ready; // restore saved codes before new ones arrive
  if (ws && (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING)) return;
  const s = await settings();
  if (ws && (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING)) return;
  if (!s.token) return; // the companion is optional
  try {
    ws = new WebSocket(`ws://127.0.0.1:${s.port}/ws?token=${encodeURIComponent(s.token)}`);
  } catch {
    scheduleReconnect();
    return;
  }
  ws.onopen = () => {
    connected = true;
    retry = 0;
  };
  ws.onmessage = (ev) => {
    let msg;
    try {
      msg = JSON.parse(ev.data);
    } catch {
      return;
    }
    if (msg.type === 'hello') {
      for (const c of msg.codes || []) {
        upsert(fromCompanion(c));
        if (c && c.used) clearNotification(c.id);
      }
      broadcastCodes();
    } else if (msg.type === 'code') {
      const code = fromCompanion(msg.code);
      upsert(code);
      noteArrival(code);
      broadcastCodes(code);
      notify(code);
    } else if (msg.type === 'used' && typeof msg.id === 'string') {
      // Another client (phone, second browser) used the code: grey it out and drop its notification
      if (markUsed(msg.id)) broadcastCodes();
    }
  };
  ws.onclose = () => {
    connected = false;
    scheduleReconnect();
  };
  ws.onerror = () => {};
}

function scheduleReconnect() {
  retry = Math.min(retry + 1, 6);
  setTimeout(connect, Math.min(1000 * 2 ** retry, 30_000));
}

// Heartbeat: keeps the connection and the service worker alive
setInterval(() => {
  if (ws && ws.readyState === WebSocket.OPEN) ws.send(JSON.stringify({ type: 'ping' }));
  ready.then(() => prune());
}, 20_000);

// Keepalive alarm, every 30 s, only while there is something to keep: a companion connection to re-open
// (token set), codes whose expiry must be purged, tabs waiting for a code, or the popup's "don't auto-submit
// on this site" offer. Otherwise the worker is left to sleep instead of being woken 120 times an hour.
const KEEPALIVE = 'keepalive';
let keepaliveOn = null; // null until the alarm list was checked once
let keepaliveQueue = Promise.resolve();

function updateKeepalive() {
  keepaliveQueue = keepaliveQueue
    .then(async () => {
      pruneAutoSubmitted();
      const offer = autoSubmitted.size > 0;
      const need = codes.length > 0 || otpTabs.size > 0 || offer || !!(await settings()).token;
      if (keepaliveOn === null) keepaliveOn = !!(await chrome.alarms.get(KEEPALIVE));
      if (need === keepaliveOn) return;
      keepaliveOn = need;
      if (need) await chrome.alarms.create(KEEPALIVE, { periodInMinutes: 0.5 });
      else await chrome.alarms.clear(KEEPALIVE);
    })
    .catch((e) => console.warn('[keepalive]', e && e.message));
  return keepaliveQueue;
}

ready.then(updateKeepalive);
// Created once, not on every start: a worker that starts more often than every 2 h would otherwise push it back forever
chrome.alarms
  .get('ms-renew')
  .then((a) => a || chrome.alarms.create('ms-renew', { periodInMinutes: 120 }))
  .catch((e) => console.warn('[alarms]', e && e.message));
chrome.alarms.onAlarm.addListener((a) => {
  if (a.name === 'ms-renew') self.CAAuth.maintain();
  else {
    ready.then(() => {
      prune(); // expiry purge, also after the worker was asleep
      updateKeepalive();
    });
    connect();
  }
});
chrome.runtime.onStartup.addListener(() => {
  connect();
  self.CAAuth.maintain();
});
chrome.runtime.onInstalled.addListener((d) => {
  connect();
  if (d.reason === 'install') chrome.runtime.openOptionsPage();
});
chrome.storage.onChanged.addListener((changes, area) => {
  if (area === 'local' && ['port', 'token', 'autoSubmit', 'noAutoSubmitSites'].some((k) => k in changes)) dropSettings();
  // Only changes to the companion connection reconnect (not tokens or accounts)
  if (area !== 'local' || !('port' in changes || 'token' in changes)) return;
  updateKeepalive();
  if (ws) ws.close();
  ws = null;
  connect();
});

chrome.notifications.onClicked.addListener((id) => {
  const m = /^reauth-(google|microsoft)$/.exec(id);
  if (m) self.CAAuth.signIn(m[1]).catch((e) => console.warn('[auth]', e.message));
});

// ------------------------------------------------------------------ polling the mailboxes (burst)

const burst = { until: 0, since: 0, timer: null, found: false, gmail: null, skip: new Set(), gen: 0 };
const seenMail = new Set();

function startMailBurst() {
  const now = Date.now();
  if (burst.until > now && !burst.found) {
    burst.until = now + BURST_MS; // already running -> extend it
    return;
  }
  burst.until = now + BURST_MS;
  burst.since = now - LOOKBACK_MS;
  burst.found = false;
  burst.gmail = { historyId: null }; // first poll by list (after:), then by history
  burst.skip = new Set();
  clearTimeout(burst.timer);
  pollLoop(++burst.gen); // a loop of an earlier burst that is still mid-poll stops by itself
}

async function waitingHosts() {
  const hosts = [];
  for (const tabId of otpTabs.keys()) {
    const tab = await chrome.tabs.get(tabId).catch(() => null);
    if (tab) hosts.push(Core.hostOf(tab.url));
  }
  return hosts;
}

/** A code arrived: end the burst only if it belongs to a waiting tab's site */
async function noteArrival(code) {
  if (!burst.until || burst.found) return;
  const domains = Core.waitingDomains(await waitingHosts());
  if (Core.endsBurst(code, domains)) burst.found = true;
}

async function pollLoop(gen) {
  if (gen !== burst.gen) return;
  if (!Core.shouldPoll(burst, Date.now())) {
    burst.until = 0;
    return;
  }
  try {
    await pollOnce();
  } catch (e) {
    console.warn('[mail]', e.message);
  }
  if (gen === burst.gen) burst.timer = setTimeout(pollLoop, BURST_INTERVAL_MS, gen);
}

async function pollOnce() {
  const accounts = await self.CAAuth.getAccounts();
  const jobs = [];
  if (accounts.google && !burst.skip.has('google')) jobs.push(pollProvider('google', pollGmail));
  if (accounts.microsoft && !burst.skip.has('microsoft')) jobs.push(pollProvider('microsoft', pollOutlook));
  if (!jobs.length) burst.until = 0;
  await Promise.all(jobs);
}

async function pollProvider(provider, fn) {
  try {
    await fn();
    await self.CAAuth.healthy(provider); // a working call clears this provider's sign-in problem (not the other's)
  } catch (e) {
    if (e.authNeeded) burst.skip.add(provider); // the user has to click -> the notification is already there
    else if (e.status === 401) {
      // First 401: drop the token and refresh on the next poll. A 401 right after that refresh: sign in again.
      if (await self.CAAuth.unauthorized(provider)) burst.skip.add(provider);
    } else if (e.status === 429 || e.status === 403) burst.skip.add(provider);
    else if (e.transient) console.warn(`[${provider}] transient:`, e.message); // offline, network, 5xx: retry next poll
    else console.warn(`[${provider}]`, e.message);
  }
}

async function pollGmail() {
  const token = await self.CAAuth.getToken('google');
  if (!token) return;
  const M = self.CAMail;
  const api = M.makeApi(token);
  const ids = await M.gmailNewIds(api, burst.gmail, burst.since);
  for (const id of ids) {
    const key = `gmail:${id}`;
    if (seenMail.has(key)) continue;
    seenMail.add(key);
    const msg = await M.gmailMessage(api, id);
    if (msg.skip || msg.receivedAt < burst.since) continue;
    const found = Core.findCode(msg);
    if (found) await addMailCode(Core.buildCode(msg, found));
  }
}

async function pollOutlook() {
  const token = await self.CAAuth.getToken('microsoft');
  if (!token) return;
  const M = self.CAMail;
  const msgs = await M.graphNewMessages(M.makeApi(token, undefined, M.GRAPH_TEXT_HEADERS), burst.since);
  for (const msg of msgs) {
    const key = `outlook:${msg.id}`;
    if (seenMail.has(key)) continue;
    seenMail.add(key);
    const found = Core.findCode(msg);
    if (!found) continue;
    // fetch the headers for the sender check only for mails with a code
    msg.authResults = await M.graphAuthResults(M.makeApi(token), msg.id).catch(() => []);
    await addMailCode(Core.buildCode(msg, found));
  }
}

async function addMailCode(code) {
  if (!code || codes.some((c) => c.id === code.id)) return;
  if (seenMail.size > 2000) seenMail.clear();
  upsert(code);
  await noteArrival(code); // an unrelated code no longer ends the burst
  broadcastCodes(code);
  notify(code);
}

// ------------------------------------------------------------------ delivery to the pages

function notificationId(codeId) {
  return `code-${codeId}`;
}

function clearNotification(codeId) {
  Promise.resolve(chrome.notifications.clear(notificationId(codeId))).catch(() => {});
}

function notify(code) {
  // Small OS notification, useful when no code field is open right now
  chrome.notifications.create(notificationId(code.id), {
    type: 'basic',
    iconUrl: 'icons/128.png',
    // Spam or unverified codes show only their first two characters ("12••••")
    title: `${code.serviceName || self.CAI18n.t('codeFallback')}: ${Core.notificationCode(code)}`,
    message: `${sourceLabel(code.source)} · ${code.from}`,
    priority: 0,
    silent: true,
  });
}

function sourceLabel(s) {
  return s === 'sms' ? 'SMS' : s === 'gmail' ? 'Gmail' : s === 'outlook' ? 'Outlook' : s;
}

/**
 * The codes as a page shows them: each with `view` (does it belong to the page, masked display, may it be filled
 * in or submitted without a click, deadline), decided for the tab's top-level URL as Chrome reports it, never for
 * what a page or frame says about itself. `site`: the page's registrable domain (for "don't auto-submit here").
 */
function pageCodes(pageUrl, s) {
  const v = Core.pageView(codes, pageUrl || '', { now: Date.now(), autoSubmit: s.autoSubmit, noAutoSubmitSites: s.noAutoSubmitSites });
  return { codes: codes.map((c, i) => ({ ...c, view: v.codes[i] })), site: v.site };
}

async function broadcastCodes(newCode) {
  prune();
  const s = await settings();
  for (const [tabId, frames] of otpTabs) {
    // What counts is the address of the tab's top-level page, not that of an embedded frame
    const tab = await chrome.tabs.get(tabId).catch(() => null);
    if (!tab) {
      forgetTab(tabId);
      continue;
    }
    const msg = { type: 'codes', ...pageCodes(tab.url, s), newCodeId: newCode ? newCode.id : null };
    for (const [frameId, documentId] of frames) {
      // To the registered document, not to whatever the frame shows now; a failed send drops only that
      // document, not one that registered the frame again meanwhile (as in dropGoneDocuments)
      chrome.tabs
        .sendMessage(tabId, msg, documentId ? { documentId } : { frameId })
        .catch(() => {
          const now = otpTabs.get(tabId);
          if (now && now.get(frameId) === documentId) dropFrame(tabId, frameId, documentId);
        });
    }
  }
}

function nudge(hostname) {
  if (ws && ws.readyState === WebSocket.OPEN) ws.send(JSON.stringify({ type: 'nudge', hostname }));
}

// ------------------------------------------------------------------ tabs waiting for a code

// A tab waits for a code while one of its documents shows a code field. It stops waiting when the tab is
// closed or discarded, when the content script reports that the field is gone (or the page is left), and when the tab's
// documents went away: on a top-level update of a waiting tab, each registered document is asked whether it
// is still there (a ping to its documentId fails once the frame moved on to another document). A same-document
// navigation (history.pushState, #hash) also reports status "loading" with a new URL, so the status alone
// cannot tell them apart. Without this, a tab that once showed a code field kept the keepalive alarm running
// and let a later focus on any field restart the mailbox polling, until it was closed.
//
// tabs.onUpdated and tabs.onRemoved fire for every tab of the browser and would wake the sleeping worker on
// every page load and every closed tab, so their listeners are only registered while they have something to
// do (the keepalive alarm keeps the worker running then): onUpdated while some tab waits, onRemoved while
// some tab waits or holds the popup's "don't auto-submit" offer. Both registries live in memory only, so a
// restarted worker starts with neither listener. A listener still registered when the worker stopped would
// keep waking it: it is removed at the next start by adding and removing it once (the browser keeps one
// wake-up registration per event and worker).
chrome.tabs.onUpdated.addListener(onTabUpdated);
chrome.tabs.onUpdated.removeListener(onTabUpdated);
chrome.tabs.onRemoved.addListener(onTabRemoved);
chrome.tabs.onRemoved.removeListener(onTabRemoved);
const tabWatch = { updated: false, removed: false };

function watchTabs() {
  const updated = otpTabs.size > 0;
  const removed = updated || autoSubmitted.size > 0;
  if (updated !== tabWatch.updated) {
    tabWatch.updated = updated;
    if (updated) chrome.tabs.onUpdated.addListener(onTabUpdated);
    else chrome.tabs.onUpdated.removeListener(onTabUpdated);
  }
  if (removed !== tabWatch.removed) {
    tabWatch.removed = removed;
    if (removed) chrome.tabs.onRemoved.addListener(onTabRemoved);
    else chrome.tabs.onRemoved.removeListener(onTabRemoved);
  }
}

/** Forget "don't auto-submit" offers that ran out (the popup no longer shows them) */
function pruneAutoSubmitted(now = Date.now()) {
  for (const [tabId, entry] of autoSubmitted) if (now - entry.at > AUTO_SUBMITTED_OFFER_MS) autoSubmitted.delete(tabId);
  watchTabs();
}

function registerFrame(tabId, frameId, documentId) {
  if (!otpTabs.has(tabId)) otpTabs.set(tabId, new Map());
  otpTabs.get(tabId).set(frameId, documentId || null);
  watchTabs();
  if (keepaliveOn !== true) updateKeepalive();
}

function forgetTab(tabId) {
  if (!otpTabs.delete(tabId)) return;
  watchTabs();
  updateKeepalive();
}

/** Drop one frame of a waiting tab; with `documentId`, only if that frame still holds this document */
function dropFrame(tabId, frameId, documentId) {
  const frames = otpTabs.get(tabId);
  if (!frames || !frames.has(frameId)) return;
  if (documentId && frames.get(frameId) && frames.get(frameId) !== documentId) return; // a newer document reported since
  frames.delete(frameId);
  if (!frames.size) forgetTab(tabId);
}

/** Ask each registered document of the tab whether it is still there; drop the ones that are gone */
async function dropGoneDocuments(tabId) {
  const frames = otpTabs.get(tabId);
  if (!frames) return;
  await Promise.all(
    [...frames].map(async ([frameId, documentId]) => {
      if (!documentId) return; // registered without a documentId: left to onTabRemoved and the content script
      const alive = await chrome.tabs.sendMessage(tabId, { type: 'alive' }, { documentId }).then(() => true, () => false);
      if (!alive) dropFrame(tabId, frameId, documentId);
    }),
  );
}

function onTabUpdated(tabId, change) {
  if (!otpTabs.has(tabId)) return;
  if (change.discarded) forgetTab(tabId);
  else if (change.status || change.url) dropGoneDocuments(tabId).catch((e) => console.warn('[tabs]', e && e.message));
}

function onTabRemoved(tabId) {
  otpTabs.delete(tabId);
  autoSubmitted.delete(tabId);
  watchTabs();
  updateKeepalive();
}

/** Site of a recent automatic submit in this tab that is not excluded yet, for the popup's offer */
function autoSubmittedSite(tabId, excluded) {
  const entry = autoSubmitted.get(tabId);
  if (!entry || Date.now() - entry.at > AUTO_SUBMITTED_OFFER_MS || excluded.includes(entry.site)) return null;
  return entry.site;
}

chrome.runtime.onMessage.addListener((msg, sender, sendResponse) => {
  (async () => {
    await ready; // answer from the restored codes, not an empty list
    const tabId = sender.tab && sender.tab.id;
    if (msg.type === 'otp-field') {
      // The content script reports a code field -> poll the mailboxes now
      if (tabId != null) registerFrame(tabId, sender.frameId || 0, sender.documentId);
      connect();
      nudge(msg.hostname);
      startMailBurst();
      prune();
      sendResponse({ ...pageCodes(sender.tab && sender.tab.url, await settings()), connected });
    } else if (msg.type === 'otp-field-gone') {
      // The frame's code field disappeared, or the page was left: this frame no longer waits for a code
      if (tabId != null) dropFrame(tabId, sender.frameId || 0, sender.documentId);
      sendResponse({ ok: true });
    } else if (msg.type === 'get-codes') {
      if (tabId != null && otpTabs.has(tabId)) startMailBurst();
      prune();
      sendResponse({ ...pageCodes(sender.tab && sender.tab.url, await settings()), connected });
    } else if (msg.type === 'code-for-page') {
      // "Fill on this page" from the popup: the frame asks for the code by id; it gets it only if the code
      // belongs to the tab's page (decided here from the tab's URL, not by the page or the popup)
      const c = codes.find((x) => x.id === msg.id);
      let reason = null;
      if (!c) reason = 'unknown';
      else if (tabId == null || !Core.matchesHere(c, sender.tab.url)) reason = 'foreign';
      else if (c.used || !alive(c, Date.now())) reason = 'used';
      sendResponse(reason ? { ok: false, reason } : { ok: true, id: c.id, code: String(c.code) });
    } else if (msg.type === 'used') {
      // Filled in on a page (content.js) or copied / filled from the popup
      const changed = markUsed(msg.id);
      sendResponse({ ok: true });
      // From the popup: let the pages drop the code from their suggestion bars as well
      if (changed && tabId == null) broadcastCodes();
      await reportUsed(msg.id);
    } else if (msg.type === 'auto-submitted') {
      const site = tabId != null ? Core.siteOf(sender.tab.url) : null;
      if (site) {
        autoSubmitted.set(tabId, { site, at: Date.now() });
        watchTabs();
        if (keepaliveOn !== true) updateKeepalive();
      }
      sendResponse({ ok: !!site });
    } else if (msg.type === 'no-auto-submit') {
      // From the page's toast: the site comes from the tab's top-level URL as Chrome reports it, never
      // from the page. From the popup (no sender tab): the site of the last automatic submit in that tab.
      let site = null;
      if (tabId != null) site = await addNoAutoSubmitSite(sender.tab.url);
      else if (Number.isInteger(msg.tabId) && autoSubmitted.has(msg.tabId)) site = await addNoAutoSubmitSite(autoSubmitted.get(msg.tabId).site);
      sendResponse({ ok: !!site, site });
    } else if (msg.type === 'status') {
      // From the popup: the codes as the active tab (msg.tabId) shows them
      const [s, auth] = await Promise.all([settings(), self.CAAuth.status()]);
      const offer = Number.isInteger(msg.tabId) ? autoSubmittedSite(msg.tabId, s.noAutoSubmitSites) : null;
      const tab = Number.isInteger(msg.tabId) ? await chrome.tabs.get(msg.tabId).catch(() => null) : null;
      sendResponse({ connected, ...pageCodes(tab && tab.url, s), port: s.port, hasToken: !!s.token, auth, autoSubmittedSite: offer });
    } else if (msg.type === 'auth-status') {
      sendResponse(await self.CAAuth.status());
    } else if (msg.type === 'auth-signin') {
      try {
        const account = await self.CAAuth.signIn(msg.provider);
        sendResponse({ ok: true, email: account && account.email });
      } catch (e) {
        sendResponse({ ok: false, error: e.message });
      }
    } else if (msg.type === 'auth-signout') {
      await self.CAAuth.signOut(msg.provider);
      sendResponse({ ok: true });
    }
  })();
  return true;
});

connect();
