'use strict';

const $ = (id) => document.getElementById(id);

async function load() {
  const s = { port: 47823, token: '', autoSubmit: true, ...(await chrome.storage.local.get(['port', 'token', 'autoSubmit'])) };
  $('token').value = s.token;
  $('port').value = s.port;
  $('autoSubmit').checked = s.autoSubmit;
  refresh();
}

async function refresh() {
  const st = await chrome.runtime.sendMessage({ type: 'status' }).catch(() => null);
  $('status').textContent = !st
    ? 'Status unbekannt'
    : !st.hasToken
      ? 'Noch kein Token eingetragen.'
      : st.connected
        ? `✓ Verbunden mit dem Code-Dienst (Port ${st.port}). ${st.codes.length} aktuelle(r) Code(s).`
        : `✗ Keine Verbindung zu 127.0.0.1:${st.port} – läuft der Code-Dienst?`;
}

$('save').addEventListener('click', async () => {
  await chrome.storage.local.set({
    token: $('token').value.trim(),
    port: Number($('port').value) || 47823,
    autoSubmit: $('autoSubmit').checked,
  });
  $('status').textContent = 'Gespeichert – verbinde …';
  setTimeout(refresh, 1500);
});

load();
setInterval(refresh, 3000);
