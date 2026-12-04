'use strict';

const { t, apply } = self.CAI18n;
const $ = (id) => document.getElementById(id);
const send = (msg) => chrome.runtime.sendMessage(msg).catch(() => null);

/** The OAuth redirect URI of this extension, as chrome.identity reports it (https://<id>.chromiumapp.org/) */
function redirectUrl() {
  try {
    return chrome.identity.getRedirectURL();
  } catch {
    return '';
  }
}

async function load() {
  const s = { port: 47823, token: '', autoSubmit: true, clientIds: {}, ...(await chrome.storage.local.get(['port', 'token', 'autoSubmit', 'clientIds'])) };
  $('token').value = s.token;
  $('port').value = s.port;
  $('autoSubmit').checked = s.autoSubmit;
  $('cidGoogle').value = s.clientIds.google || '';
  $('cidMicrosoft').value = s.clientIds.microsoft || '';
  await renderAccounts();
  await renderSites();
  await renderBrowserHints();
  refresh();
}

let refocusSites = false;

/** Sites the user excluded from automatic submit; Remove takes effect at once */
async function renderSites() {
  const { noAutoSubmitSites } = await chrome.storage.local.get('noAutoSubmitSites');
  const sites = Array.isArray(noAutoSubmitSites) ? noAutoSubmitSites : [];
  const list = $('noAutoSites');
  list.textContent = '';
  if (!sites.length) {
    const li = document.createElement('li');
    li.className = 'none';
    li.textContent = t('optionsNoAutoSubmitNone');
    list.appendChild(li);
  }
  for (const site of sites) {
    const li = document.createElement('li');
    const name = document.createElement('span');
    name.textContent = site;
    const remove = document.createElement('button');
    remove.type = 'button';
    remove.className = 'secondary';
    remove.textContent = t('optionsRemove');
    remove.setAttribute('aria-label', t('optionsRemoveSite', site));
    remove.addEventListener('click', async () => {
      const cur = (await chrome.storage.local.get('noAutoSubmitSites')).noAutoSubmitSites;
      refocusSites = true; // the list is rebuilt from storage.onChanged; keep keyboard focus in it
      await chrome.storage.local.set({ noAutoSubmitSites: (Array.isArray(cur) ? cur : []).filter((s) => s !== site) });
    });
    li.append(name, remove);
    list.appendChild(li);
  }
  if (refocusSites) {
    refocusSites = false;
    (list.querySelector('button') || $('autoSubmit')).focus();
  }
}

/** The exact redirect URI to register in an own OAuth client, and hints for Brave and Microsoft Edge */
async function renderBrowserHints() {
  const brave = !!(navigator.brave && (await Promise.resolve(navigator.brave.isBrave()).catch(() => false)));
  const brands = (navigator.userAgentData && navigator.userAgentData.brands) || [];
  const edge = !brave && (brands.some((b) => /Edge/i.test(b.brand)) || / Edg\//.test(navigator.userAgent));
  $('braveHint').hidden = !brave;
  $('edgeHint').hidden = !edge;
  if (brave) $('clientIdBox').open = true;
}

async function renderAccounts(errors = {}) {
  const st = await send({ type: 'auth-status' });
  if (!st) return;
  $('redirect').value = redirectUrl() || st.redirectUrl || '';
  for (const p of ['google', 'microsoft']) {
    const box = $(`acc-${p}`);
    const info = st[p];
    const state = box.querySelector('[data-state]');
    const signin = box.querySelector('[data-signin]');
    const signout = box.querySelector('[data-signout]');
    state.className = 'state';
    if (errors[p]) {
      state.textContent = errors[p];
      state.classList.add('err');
    } else if (!info.configured) {
      state.textContent = t('stateNotConfigured');
    } else if (info.email !== null) {
      state.textContent = t('stateSignedInAs', info.email || t('stateUnknownEmail'));
      state.classList.add('on');
    } else {
      state.textContent = t('stateSignedOut');
    }
    signin.hidden = info.email !== null;
    signin.disabled = !info.configured;
    signout.hidden = info.email === null;
  }
}

for (const p of ['google', 'microsoft']) {
  const box = $(`acc-${p}`);
  box.querySelector('[data-signin]').addEventListener('click', async (e) => {
    e.target.disabled = true;
    box.querySelector('[data-state]').textContent = t('stateSigningIn');
    const r = await send({ type: 'auth-signin', provider: p });
    await renderAccounts(r && !r.ok ? { [p]: t('stateSignInFailed', r.error) } : {});
  });
  box.querySelector('[data-signout]').addEventListener('click', async () => {
    await send({ type: 'auth-signout', provider: p });
    await renderAccounts();
  });
}

async function refresh() {
  const st = await send({ type: 'status' });
  const parts = [];
  if (!st) parts.push(t('statusUnknown'));
  else {
    const signed = ['google', 'microsoft'].filter((p) => st.auth && st.auth[p] && st.auth[p].email !== null);
    parts.push(signed.length ? t('statusMailboxes', signed.map((p) => (p === 'google' ? 'Gmail' : 'Outlook')).join(', ')) : t('statusNoMailbox'));
    if (st.hasToken) parts.push((st.connected ? t('statusCompanionOn', st.port) : t('statusCompanionOff', st.port)));
    const n = st.codes.length;
    parts.push(n === 0 ? t('statusCodesNone') : n === 1 ? t('statusCodesOne') : t('statusCodesMany', n));
  }
  const text = parts.join(' ');
  // Only on change: the live region would otherwise be re-announced every 3 s
  if ($('status').textContent !== text) $('status').textContent = text;
}

$('save').addEventListener('click', async () => {
  await chrome.storage.local.set({
    token: $('token').value.trim(),
    port: Number($('port').value) || 47823,
    autoSubmit: $('autoSubmit').checked,
    clientIds: { google: $('cidGoogle').value.trim(), microsoft: $('cidMicrosoft').value.trim() },
  });
  $('status').textContent = t('optionsSaved');
  await renderAccounts();
  setTimeout(refresh, 1500);
});

$('copyRedirect').addEventListener('click', async () => {
  const value = $('redirect').value;
  try {
    await navigator.clipboard.writeText(value);
    $('redirectCopied').textContent = t('optionsCopied');
  } catch {
    $('redirect').select(); // clipboard blocked: leave it selected for Ctrl+C
    $('redirectCopied').textContent = t('optionsCopyManually');
  }
});

chrome.storage.onChanged.addListener((changes, area) => {
  if (area === 'local' && 'noAutoSubmitSites' in changes) renderSites();
});

apply(document);
load();
// Status every 3 s while the page is visible; a hidden options tab does not keep asking the service worker
setInterval(() => document.hidden || refresh(), 3000);
document.addEventListener('visibilitychange', () => document.hidden || refresh());
