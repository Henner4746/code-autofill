'use strict';

// Popup: recent codes as buttons (click copies), with grouped digits, the time left, and "Fill on this
// page" when the code belongs to the active tab. Codes of another service than the active page stay masked
// until a first click reveals them; used codes are greyed out. Which page a code belongs to, its reading groups,
// its masked form and its deadline come from the service worker (codehop-core) with each code as `view`.

const { t, apply, ago } = self.CAI18n;
const src = (s) => (s === 'sms' ? 'SMS' : s === 'gmail' ? 'Gmail' : s === 'outlook' ? 'Outlook' : s);
const $ = (id) => document.getElementById(id);

let tab = null; // active tab: { id, url }
const revealed = new Set(); // foreign codes the user revealed in this popup
const rows = []; // { code, node } for the countdown

function webPage(url) {
  return /^https?:\/\//i.test(url || '');
}

// A code without the worker's view (should not happen): foreign, masked, expired
const NO_VIEW = { match: false, foreign: true, masked: '••••••', groups: [], deadline: 0 };

function view(c) {
  return c.view || NO_VIEW;
}

function deadline(c) {
  return view(c).deadline;
}

function expired(c, now = Date.now()) {
  return deadline(c) <= now;
}

/** "expires in 7 min", rounded up so the last minute reads "expires in under a minute" */
function expiresText(c, now = Date.now()) {
  const ms = deadline(c) - now;
  if (ms <= 0) return t('popupExpired');
  const min = Math.ceil(ms / 60_000);
  return min <= 1 ? t('popupExpiresSoon') : t('popupExpiresIn', min);
}

/** Codes of another service than the active web page are masked behind a two-step reveal */
function masked(c) {
  return !!tab && webPage(tab.url) && view(c).foreign && !revealed.has(c.id);
}

function say(text) {
  const live = $('live');
  live.textContent = '';
  setTimeout(() => (live.textContent = text), 50);
}

function codeNode(c) {
  const box = document.createElement('span');
  box.className = 'code';
  const parts = masked(c) ? [view(c).masked] : view(c).groups;
  for (const part of parts) {
    const g = document.createElement('span');
    g.textContent = part;
    box.appendChild(g);
  }
  return box;
}

function metaText(c) {
  const who = c.serviceName || (c.from || '').replace(/<.*>/, '').trim() || t('unknownSender');
  const parts = [who, src(c.source), ago(c.receivedAt)];
  if (c.used) parts.push(t('popupUsed'));
  return parts.join(' · ');
}

function renderRow(c) {
  const li = document.createElement('li');
  const foreign = masked(c);
  li.className = 'row' + (c.used ? ' used' : '') + (foreign ? ' foreign' : '') + (expired(c) ? ' expired' : '');

  const item = document.createElement('button');
  item.type = 'button';
  item.className = 'item';
  const meta = document.createElement('span');
  meta.className = 'meta';
  meta.textContent = foreign ? t('popupForeignMeta', c.serviceName || c.domains[0] || t('codeFallback')) : metaText(c);
  const sub = document.createElement('span');
  sub.className = 'sub';
  const exp = document.createElement('span');
  exp.className = 'exp';
  exp.textContent = expiresText(c);
  const act = document.createElement('span');
  act.className = 'act';
  act.textContent = foreign ? t('popupReveal') : t('popupCopy');
  sub.append(exp, act);
  item.append(codeNode(c), meta, sub);
  item.title = foreign ? t('popupRevealTitle') : t('popupClickToCopy');
  if (foreign) item.setAttribute('aria-label', `${t('barMaskedCode', String(c.code).slice(-2))}. ${meta.textContent}. ${exp.textContent}. ${act.textContent}`);
  item.disabled = expired(c);
  item.addEventListener('click', () => onItem(c, li));
  li.appendChild(item);

  // Used codes say so in their details; the fill button is only offered for codes that can still be used
  if (tab && webPage(tab.url) && !c.used) {
    const fill = document.createElement('button');
    fill.type = 'button';
    fill.className = 'fill';
    const ok = view(c).match && !expired(c);
    fill.disabled = !ok;
    const unknown = !(c.domains || []).length;
    fill.textContent = ok ? t('popupFill') : unknown ? t('popupFillUnknown') : t('popupFillNotHere');
    if (ok) fill.addEventListener('click', () => onFill(c, fill));
    li.appendChild(fill);
  }
  rows.push({ code: c, exp, item, li });
  return li;
}

async function onItem(c, li) {
  if (masked(c)) {
    // First click: reveal (the phishing guard); second click copies
    revealed.add(c.id);
    const old = rows.findIndex((r) => r.li === li);
    if (old >= 0) rows.splice(old, 1);
    const fresh = renderRow(c);
    li.replaceWith(fresh);
    fresh.querySelector('.item').focus();
    say(t('popupRevealed', c.serviceName || t('codeFallback')));
    return;
  }
  try {
    await navigator.clipboard.writeText(String(c.code));
  } catch {
    say(t('popupCopyFailed'));
    return;
  }
  const act = li.querySelector('.act');
  act.textContent = t('popupCopied');
  say(t('popupCopied'));
  if (!c.used) {
    c.used = true;
    li.classList.add('used');
    li.querySelector('.meta').textContent = metaText(c);
    const fill = li.querySelector('.fill');
    if (fill) fill.remove();
    // Marks it used here and, with the companion connected, on the phone and other clients too
    chrome.runtime.sendMessage({ type: 'used', id: c.id }).catch(() => {});
  }
}

async function onFill(c, button) {
  button.disabled = true;
  // Same fill path as a click in the suggestion bar; only frames with a code field answer, and they get the code
  // from the service worker only if it belongs to the tab's page
  const r = await chrome.tabs.sendMessage(tab.id, { type: 'fill', id: c.id }).catch(() => null);
  if (r && r.ok) {
    button.textContent = t('popupFilled');
    say(t('popupFilled'));
    setTimeout(() => window.close(), 700);
  } else {
    button.disabled = false;
    button.textContent = t('popupFill');
    say(t('popupNoField'));
    button.title = t('popupNoField');
  }
}

function renderOffer(site) {
  const box = $('offer');
  box.textContent = '';
  box.hidden = !site;
  if (!site) return;
  const text = document.createElement('div');
  text.textContent = t('popupAutoSubmitted', site);
  const btn = document.createElement('button');
  btn.type = 'button';
  btn.textContent = t('toastNoAutoSubmit');
  btn.addEventListener('click', async () => {
    const r = await chrome.runtime.sendMessage({ type: 'no-auto-submit', tabId: tab.id }).catch(() => null);
    box.textContent = r && r.ok ? t('toastNoAutoSubmitSaved', r.site) : t('popupActionFailed');
    say(box.textContent);
  });
  box.append(text, btn);
}

async function render() {
  [tab] = await chrome.tabs.query({ active: true, currentWindow: true }).catch(() => [null]);
  const st = await chrome.runtime.sendMessage({ type: 'status', tabId: tab ? tab.id : undefined }).catch(() => null);
  const signedIn = !!(st && st.auth && ['google', 'microsoft'].some((p) => st.auth[p] && st.auth[p].email !== null));
  const on = !!(st && (st.connected || signedIn));
  $('dot').classList.toggle('on', on);
  $('dot').setAttribute('aria-label', on ? t('popupSourceOn') : t('popupSourceOff'));
  renderOffer(st && st.autoSubmittedSite);
  const list = $('list');
  list.textContent = '';
  rows.length = 0;
  const codes = (st && st.codes) || [];
  if (!codes.length) {
    const empty = document.createElement('li');
    empty.className = 'empty';
    // The sign-in hint only when no source is set up for certain: not when the status request failed, nor
    // when a companion is configured but disconnected for the moment
    const noSource = !!(st && st.auth && !st.connected && st.hasToken === false &&
      ['google', 'microsoft'].every((p) => st.auth[p] && st.auth[p].email === null));
    empty.textContent = noSource ? t('popupEmptyNoSource') : t('popupEmpty');
    list.appendChild(empty);
    return;
  }
  for (const c of codes) list.appendChild(renderRow(c));
}

/** Countdown: refresh the "expires in" text; an expired code can no longer be copied or filled */
function tick() {
  const now = Date.now();
  for (const r of rows) {
    r.exp.textContent = expiresText(r.code, now);
    if (expired(r.code, now) && !r.li.classList.contains('expired')) {
      r.li.classList.add('expired');
      r.item.disabled = true;
      const fill = r.li.querySelector('.fill');
      if (fill) {
        fill.disabled = true;
        fill.textContent = t('popupExpired');
      }
    }
  }
}

apply(document);
$('opts').addEventListener('click', (e) => {
  e.preventDefault();
  chrome.runtime.openOptionsPage();
});
render();
setInterval(tick, 10_000);
