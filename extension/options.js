'use strict';

const { t, apply } = self.CAI18n;
const $ = (id) => document.getElementById(id);
const send = (msg) => chrome.runtime.sendMessage(msg).catch(() => null);

async function load() {
  const s = { port: 47823, token: '', autoSubmit: true, clientIds: {}, ...(await chrome.storage.local.get(['port', 'token', 'autoSubmit', 'clientIds'])) };
  $('token').value = s.token;
  $('port').value = s.port;
  $('autoSubmit').checked = s.autoSubmit;
  $('cidGoogle').value = s.clientIds.google || '';
  $('cidMicrosoft').value = s.clientIds.microsoft || '';
  await renderAccounts();
  refresh();
}

async function renderAccounts(errors = {}) {
  const st = await send({ type: 'auth-status' });
  if (!st) return;
  $('redirect').textContent = st.redirectUrl;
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
  $('status').textContent = parts.join(' ');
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

apply(document);
load();
setInterval(refresh, 3000);
