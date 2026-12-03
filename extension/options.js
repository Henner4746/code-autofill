'use strict';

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
      state.textContent = 'Noch nicht eingerichtet (keine Client-ID in dieser Ausgabe)';
    } else if (info.email !== null) {
      state.textContent = `Angemeldet als ${info.email || 'unbekannt'}`;
      state.classList.add('on');
    } else {
      state.textContent = 'Nicht angemeldet';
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
    box.querySelector('[data-state]').textContent = 'Anmeldung läuft …';
    const r = await send({ type: 'auth-signin', provider: p });
    await renderAccounts(r && !r.ok ? { [p]: `Anmeldung fehlgeschlagen: ${r.error}` } : {});
  });
  box.querySelector('[data-signout]').addEventListener('click', async () => {
    await send({ type: 'auth-signout', provider: p });
    await renderAccounts();
  });
}

async function refresh() {
  const st = await send({ type: 'status' });
  const parts = [];
  if (!st) parts.push('Status unbekannt.');
  else {
    const signed = ['google', 'microsoft'].filter((p) => st.auth && st.auth[p] && st.auth[p].email !== null);
    parts.push(signed.length ? `Postfächer: ${signed.map((p) => (p === 'google' ? 'Gmail' : 'Outlook')).join(', ')}.` : 'Noch kein Postfach verbunden.');
    if (st.hasToken) parts.push(st.connected ? `Code-Dienst auf dem PC verbunden (Port ${st.port}).` : `Code-Dienst auf dem PC nicht erreichbar (127.0.0.1:${st.port}).`);
    parts.push(`${st.codes.length} aktuelle(r) Code(s).`);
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
  $('status').textContent = 'Gespeichert.';
  await renderAccounts();
  setTimeout(refresh, 1500);
});

load();
setInterval(refresh, 3000);
