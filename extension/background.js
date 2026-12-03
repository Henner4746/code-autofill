'use strict';

// Verbindung zum lokalen Code-Dienst (Companion) per WebSocket.
// Seit Chrome 116 hält eine aktive WebSocket-Verbindung mit Verkehr alle < 30 s den Service Worker wach.

const DEFAULTS = { port: 47823, token: '', autoSubmit: true };

let ws = null;
let codes = []; // neueste zuerst
let connected = false;
let retry = 0;
const otpTabs = new Map(); // tabId -> Set(frameId) mit erkanntem Code-Feld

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

async function connect() {
  if (ws && (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING)) return;
  const s = await settings();
  if (!s.token) {
    setBadge('!', '#b00020');
    return;
  }
  try {
    ws = new WebSocket(`ws://127.0.0.1:${s.port}/ws?token=${encodeURIComponent(s.token)}`);
  } catch {
    scheduleReconnect();
    return;
  }
  ws.onopen = () => {
    connected = true;
    retry = 0;
    setBadge('', '#2e7d32');
  };
  ws.onmessage = (ev) => {
    let msg;
    try {
      msg = JSON.parse(ev.data);
    } catch {
      return;
    }
    if (msg.type === 'hello') {
      codes = (msg.codes || []).slice(0, 20);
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
    setBadge('×', '#9e9e9e');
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

// Falls Chrome den Worker doch beendet hat: per Alarm wieder verbinden
chrome.alarms.create('keepalive', { periodInMinutes: 0.5 });
chrome.alarms.onAlarm.addListener(() => connect());
chrome.runtime.onStartup.addListener(connect);
chrome.runtime.onInstalled.addListener((d) => {
  connect();
  if (d.reason === 'install') chrome.runtime.openOptionsPage();
});
chrome.storage.onChanged.addListener(() => {
  if (ws) ws.close();
  ws = null;
  connect();
});

function setBadge(text, color) {
  chrome.action.setBadgeText({ text });
  chrome.action.setBadgeBackgroundColor({ color });
}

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
    if (msg.type === 'otp-field') {
      // Inhalt meldet: Hier gibt es ein Code-Feld -> Mailpostfächer sofort schneller abfragen
      const tabId = sender.tab && sender.tab.id;
      if (tabId != null) {
        if (!otpTabs.has(tabId)) otpTabs.set(tabId, new Set());
        otpTabs.get(tabId).add(sender.frameId || 0);
      }
      connect();
      nudge(msg.hostname);
      prune();
      const s = await settings();
      sendResponse({ codes, autoSubmit: s.autoSubmit, connected, topHost: hostOf(sender.tab && sender.tab.url) });
    } else if (msg.type === 'get-codes') {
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
      sendResponse({ connected, codes, port: s.port, hasToken: !!s.token });
    }
  })();
  return true;
});

connect();
