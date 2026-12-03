'use strict';

// Hintergrund der Erweiterung. Zwei Quellen für Codes:
//  1. Direkt angemeldete Konten (Gmail, Outlook.com): Sobald eine Seite ein Code-Feld zeigt, fragt die
//     Erweiterung die Postfächer 3 Minuten lang alle 3 Sekunden ab (lib/mail.js, lib/pipeline.js, auth.js).
//  2. Optional der Code-Dienst auf dem PC (Companion) per WebSocket – liefert u. a. SMS-Codes vom Handy.
// Seit Chrome 116 hält eine aktive WebSocket-Verbindung mit Verkehr alle < 30 s den Service Worker wach.

importScripts('config.js', 'lib/extract.js', 'lib/pipeline.js', 'lib/mail.js', 'auth.js');

const DEFAULTS = { port: 47823, token: '', autoSubmit: true };
const BURST_MS = 180_000; // so lange nach dem Erscheinen eines Code-Felds abfragen
const BURST_INTERVAL_MS = 3_000;
const LOOKBACK_MS = 5 * 60_000; // Mails der letzten 5 Minuten beim Start mitnehmen

let ws = null;
let codes = []; // neueste zuerst
let connected = false;
let retry = 0;
const otpTabs = new Map(); // tabId -> Set(frameId) mit erkanntem Code-Feld

const servicesPromise = fetch(chrome.runtime.getURL('lib/services.json'))
  .then((r) => r.json())
  .then((list) => self.CAPipeline.prepareServices(list))
  .catch((e) => {
    console.warn('[services]', e);
    return [];
  });

async function settings() {
  return { ...DEFAULTS, ...(await chrome.storage.local.get(['port', 'token', 'autoSubmit'])) };
}

function prune() {
  const now = Date.now();
  codes = codes.filter((c) => c.expiresAt > now);
}

function upsert(code) {
  codes = [code, ...codes.filter((c) => c.id !== code.id)].sort((a, b) => b.receivedAt - a.receivedAt).slice(0, 20);
}

// ------------------------------------------------------------------ optional: Code-Dienst auf dem PC

async function connect() {
  if (ws && (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING)) return;
  const s = await settings();
  if (!s.token) return; // Companion ist optional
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
      for (const c of msg.codes || []) upsert(c);
      broadcastCodes();
    } else if (msg.type === 'code') {
      upsert(msg.code);
      broadcastCodes(msg.code);
      notify(msg.code);
    } else if (msg.type === 'used') {
      const c = codes.find((x) => x.id === msg.id);
      if (c) c.used = true;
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

// Herzschlag: hält Verbindung + Service Worker am Leben
setInterval(() => {
  if (ws && ws.readyState === WebSocket.OPEN) ws.send(JSON.stringify({ type: 'ping' }));
  prune();
}, 20_000);

chrome.alarms.create('keepalive', { periodInMinutes: 0.5 });
chrome.alarms.create('ms-renew', { periodInMinutes: 120 });
chrome.alarms.onAlarm.addListener((a) => {
  if (a.name === 'ms-renew') self.CAAuth.maintain();
  else connect();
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
  // Nur Änderungen an der Companion-Verbindung lösen einen Neuaufbau aus (nicht Tokens/Konten)
  if (area !== 'local' || !('port' in changes || 'token' in changes)) return;
  if (ws) ws.close();
  ws = null;
  connect();
});

chrome.notifications.onClicked.addListener((id) => {
  const m = /^reauth-(google|microsoft)$/.exec(id);
  if (m) self.CAAuth.signIn(m[1]).catch((e) => console.warn('[auth]', e.message));
});

// ------------------------------------------------------------------ Postfächer abfragen (Burst)

const burst = { until: 0, since: 0, timer: null, found: false, gmail: null, skip: new Set() };
const seenMail = new Set();

function startMailBurst() {
  const now = Date.now();
  if (burst.until > now) {
    burst.until = now + BURST_MS; // läuft schon -> verlängern
    return;
  }
  burst.until = now + BURST_MS;
  burst.since = now - LOOKBACK_MS;
  burst.found = false;
  burst.gmail = { historyId: null }; // erster Abruf per Liste (after:), danach per History
  burst.skip = new Set();
  clearTimeout(burst.timer);
  pollLoop();
}

async function pollLoop() {
  if (Date.now() > burst.until || burst.found) {
    burst.until = 0;
    return;
  }
  try {
    await pollOnce();
  } catch (e) {
    console.warn('[mail]', e.message);
  }
  burst.timer = setTimeout(pollLoop, BURST_INTERVAL_MS);
}

async function pollOnce() {
  const accounts = await self.CAAuth.getAccounts();
  const services = await servicesPromise;
  const jobs = [];
  if (accounts.google && !burst.skip.has('google')) jobs.push(pollProvider('google', () => pollGmail(services)));
  if (accounts.microsoft && !burst.skip.has('microsoft')) jobs.push(pollProvider('microsoft', () => pollOutlook(services)));
  if (!jobs.length) burst.until = 0;
  await Promise.all(jobs);
}

async function pollProvider(provider, fn) {
  try {
    await fn();
  } catch (e) {
    if (e.authNeeded) burst.skip.add(provider); // Nutzer muss klicken -> Benachrichtigung ist schon da
    else if (e.status === 401) await self.CAAuth.invalidate(provider);
    else if (e.status === 429 || e.status === 403) burst.skip.add(provider);
    else console.warn(`[${provider}]`, e.message);
  }
}

async function pollGmail(services) {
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
    const found = self.CAPipeline.findCode(msg);
    if (found) addMailCode(self.CAPipeline.buildCode(services, msg, found));
  }
}

async function pollOutlook(services) {
  const token = await self.CAAuth.getToken('microsoft');
  if (!token) return;
  const M = self.CAMail;
  const msgs = await M.graphNewMessages(M.makeApi(token, undefined, M.GRAPH_TEXT_HEADERS), burst.since);
  for (const msg of msgs) {
    const key = `outlook:${msg.id}`;
    if (seenMail.has(key)) continue;
    seenMail.add(key);
    const found = self.CAPipeline.findCode(msg);
    if (!found) continue;
    // Kopfzeilen für die Absenderprüfung nur bei Mails mit Code nachladen
    msg.authResults = await M.graphAuthResults(M.makeApi(token), msg.id).catch(() => []);
    addMailCode(self.CAPipeline.buildCode(services, msg, found));
  }
}

function addMailCode(code) {
  if (!code || codes.some((c) => c.id === code.id)) return;
  if (seenMail.size > 2000) seenMail.clear();
  upsert(code);
  burst.found = true;
  broadcastCodes(code);
  notify(code);
}

// ------------------------------------------------------------------ Verteilung an die Seiten

function notify(code) {
  // Kleine Systembenachrichtigung – praktisch, wenn gerade kein Code-Feld offen ist
  chrome.notifications.create(`code-${code.id}`, {
    type: 'basic',
    iconUrl: 'icon128.png',
    title: `${code.serviceName || 'Code'}: ${code.code}`,
    message: `${sourceLabel(code.source)} · ${code.from}`,
    priority: 0,
    silent: true,
  });
}

function sourceLabel(s) {
  return s === 'sms' ? 'SMS' : s === 'gmail' ? 'Gmail' : s === 'outlook' ? 'Outlook' : s;
}

function hostOf(url) {
  try {
    return new URL(url).hostname;
  } catch {
    return '';
  }
}

async function broadcastCodes(newCode) {
  prune();
  const s = await settings();
  for (const [tabId, frames] of otpTabs) {
    // Entscheidend ist die Adresse der Hauptseite im Tab – nicht die eines eingebetteten Frames
    const tab = await chrome.tabs.get(tabId).catch(() => null);
    if (!tab) {
      otpTabs.delete(tabId);
      continue;
    }
    const topHost = hostOf(tab.url);
    for (const frameId of frames) {
      chrome.tabs
        .sendMessage(tabId, { type: 'codes', codes, topHost, newCodeId: newCode ? newCode.id : null, autoSubmit: s.autoSubmit }, { frameId })
        .catch(() => frames.delete(frameId));
    }
  }
}

function nudge(hostname) {
  if (ws && ws.readyState === WebSocket.OPEN) ws.send(JSON.stringify({ type: 'nudge', hostname }));
}

chrome.tabs.onRemoved.addListener((tabId) => otpTabs.delete(tabId));

chrome.runtime.onMessage.addListener((msg, sender, sendResponse) => {
  (async () => {
    const tabId = sender.tab && sender.tab.id;
    if (msg.type === 'otp-field') {
      // Inhalt meldet: Hier gibt es ein Code-Feld -> Postfächer jetzt abfragen
      if (tabId != null) {
        if (!otpTabs.has(tabId)) otpTabs.set(tabId, new Set());
        otpTabs.get(tabId).add(sender.frameId || 0);
      }
      connect();
      nudge(msg.hostname);
      startMailBurst();
      prune();
      const s = await settings();
      sendResponse({ codes, autoSubmit: s.autoSubmit, connected, topHost: hostOf(sender.tab && sender.tab.url) });
    } else if (msg.type === 'get-codes') {
      if (tabId != null && otpTabs.has(tabId)) startMailBurst();
      prune();
      const s = await settings();
      sendResponse({ codes, autoSubmit: s.autoSubmit, connected, topHost: hostOf(sender.tab && sender.tab.url) });
    } else if (msg.type === 'used') {
      const c = codes.find((x) => x.id === msg.id);
      if (c) c.used = true;
      if (ws && ws.readyState === WebSocket.OPEN) ws.send(JSON.stringify({ type: 'used', id: msg.id }));
      sendResponse({ ok: true });
    } else if (msg.type === 'status') {
      const s = await settings();
      const auth = await self.CAAuth.status();
      sendResponse({ connected, codes, port: s.port, hasToken: !!s.token, auth });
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
