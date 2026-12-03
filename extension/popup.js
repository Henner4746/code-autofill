'use strict';

const src = (s) => (s === 'sms' ? 'SMS' : s === 'gmail' ? 'Gmail' : s === 'outlook' ? 'Outlook' : s);

async function render() {
  const st = await chrome.runtime.sendMessage({ type: 'status' }).catch(() => null);
  const signedIn = !!(st && st.auth && ['google', 'microsoft'].some((p) => st.auth[p] && st.auth[p].email !== null));
  document.getElementById('dot').classList.toggle('on', !!(st && (st.connected || signedIn)));
  const list = document.getElementById('list');
  list.textContent = '';
  const codes = (st && st.codes) || [];
  if (!codes.length) {
    list.innerHTML = '<div class="empty">Keine aktuellen Codes</div>';
    return;
  }
  for (const c of codes) {
    const div = document.createElement('div');
    div.className = 'item' + (c.used ? ' used' : '');
    div.title = 'Klicken zum Kopieren';
    const mins = Math.round((Date.now() - c.receivedAt) / 60000);
    div.innerHTML = '<div><div class="code"></div><div class="meta"></div></div><span class="copy">Kopieren</span>';
    div.querySelector('.code').textContent = c.code;
    div.querySelector('.meta').textContent = `${c.serviceName || c.from} · ${src(c.source)} · ${mins ? `vor ${mins} Min.` : 'gerade eben'}`;
    div.addEventListener('click', async () => {
      await navigator.clipboard.writeText(c.code);
      div.querySelector('.copy').textContent = 'Kopiert';
    });
    list.appendChild(div);
  }
}

document.getElementById('opts').addEventListener('click', (e) => {
  e.preventDefault();
  chrome.runtime.openOptionsPage();
});
render();
