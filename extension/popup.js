'use strict';

const { t, apply, ago } = self.CAI18n;
const src = (s) => (s === 'sms' ? 'SMS' : s === 'gmail' ? 'Gmail' : s === 'outlook' ? 'Outlook' : s);

async function render() {
  const st = await chrome.runtime.sendMessage({ type: 'status' }).catch(() => null);
  const signedIn = !!(st && st.auth && ['google', 'microsoft'].some((p) => st.auth[p] && st.auth[p].email !== null));
  document.getElementById('dot').classList.toggle('on', !!(st && (st.connected || signedIn)));
  const list = document.getElementById('list');
  list.textContent = '';
  const codes = (st && st.codes) || [];
  if (!codes.length) {
    const empty = document.createElement('div');
    empty.className = 'empty';
    empty.textContent = t('popupEmpty');
    list.appendChild(empty);
    return;
  }
  for (const c of codes) {
    const div = document.createElement('div');
    div.className = 'item' + (c.used ? ' used' : '');
    div.title = t('popupClickToCopy');
    div.innerHTML = '<div><div class="code"></div><div class="meta"></div></div><span class="copy"></span>';
    div.querySelector('.code').textContent = c.code;
    div.querySelector('.meta').textContent = `${c.serviceName || c.from} · ${src(c.source)} · ${ago(c.receivedAt)}`;
    div.querySelector('.copy').textContent = t('popupCopy');
    div.addEventListener('click', async () => {
      await navigator.clipboard.writeText(c.code);
      div.querySelector('.copy').textContent = t('popupCopied');
    });
    list.appendChild(div);
  }
}

apply(document);
document.getElementById('opts').addEventListener('click', (e) => {
  e.preventDefault();
  chrome.runtime.openOptionsPage();
});
render();
