'use strict';

const { ImapFlow } = require('imapflow');
const { simpleParser } = require('mailparser');
const { t } = require('../i18n');

/**
 * Gmail per IMAP + App-Passwort, Push über IDLE.
 * Zwei Verbindungen: "Alle Nachrichten" (\All – auch Mails, die Filter am Posteingang vorbeischicken)
 * und Spam (\Junk – ist nicht in "Alle Nachrichten" enthalten). Nur lesend (EXAMINE), nichts wird als gelesen markiert.
 */
function startGmail({ user, appPassword, onMessage, log = console }) {
  const watchers = ['\\All', '\\Junk'].map((specialUse) =>
    watchFolder({ user, pass: appPassword.replace(/\s+/g, ''), specialUse, onMessage, log })
  );
  return {
    nudge: () => watchers.forEach((w) => w.poll()),
    status: () => watchers.map((w) => w.status()),
    stop: () => watchers.forEach((w) => w.stop()),
  };
}

function watchFolder({ user, pass, specialUse, onMessage, log }) {
  let lastUid = null;
  let uidValidity = null;
  let backoff = 2000;
  let stopped = false;
  let client = null;
  let state = t('state.starting');
  let lastError = null;
  let chain = Promise.resolve();
  const name = specialUse === '\\Junk' ? 'gmail/spam' : 'gmail/all';

  const enqueue = (fn) => (chain = chain.then(fn).catch((e) => log.warn(`[${name}]`, e.message)));

  async function processNew() {
    if (!client || !client.usable) return;
    const lock = await client.getMailboxLock(client.mailbox.path, { readOnly: true });
    let msgs;
    try {
      if (lastUid == null) return;
      msgs = await client.fetchAll(`${lastUid + 1}:*`, { uid: true, source: true, labels: true, internalDate: true }, { uid: true });
    } finally {
      lock.release();
    }
    for (const m of msgs) {
      if (m.uid <= lastUid) continue; // "n:*" liefert immer die höchste Nachricht mit
      lastUid = m.uid;
      if (m.labels && (m.labels.has('\\Sent') || m.labels.has('\\Draft'))) continue;
      await handle(m);
    }
  }

  async function handle(m) {
    const mail = await simpleParser(m.source, { skipImageLinks: true, skipTextToHtml: true });
    const fromAddr = mail.from && mail.from.value && mail.from.value[0];
    const authResults = [].concat(mail.headers.get('authentication-results') || []).map(String);
    let text = mail.text || '';
    if (!text && mail.html) text = require('html-to-text').convert(mail.html, { wordwrap: false });
    onMessage({
      source: 'gmail',
      id: `${uidValidity}:${m.uid}:${specialUse}`,
      from: fromAddr ? fromAddr.address : '',
      fromName: fromAddr ? fromAddr.name : '',
      subject: mail.subject || '',
      text,
      receivedAt: (m.internalDate || mail.date || new Date()).getTime(),
      authResults,
      spam: specialUse === '\\Junk',
    });
  }

  async function start() {
    if (stopped) return;
    state = t('state.connecting');
    client = new ImapFlow({
      host: 'imap.gmail.com',
      port: 993,
      secure: true,
      auth: { user, pass },
      logger: false,
      clientInfo: { name: 'code-autofill', version: '1.0' },
      autoIdleDelay: 500, // Standard 15 s würde neue Mails verzögern
      maxIdleTime: 5 * 60 * 1000,
    });
    let closed = false;
    const onGone = (why) => {
      if (closed) return;
      closed = true;
      state = t('state.disconnected');
      if (why) lastError = why;
      if (!stopped) setTimeout(start, backoff);
      backoff = Math.min(backoff * 2, 60_000);
    };
    client.on('error', (e) => {
      log.warn(t('gmail.error', { name, message: e.message }));
      onGone(e.message);
    });
    client.on('close', () => onGone());
    client.on('exists', () => enqueue(processNew));

    try {
      await client.connect();
      const folders = await client.list();
      const folder = folders.find((f) => f.specialUse === specialUse);
      if (!folder) {
        lastError = t('gmail.folderMissing', { folder: specialUse });
        log.warn(`[${name}] ${lastError}`);
        stopped = true;
        state = t('state.missing');
        await client.logout();
        return;
      }
      const box = await client.mailboxOpen(folder.path, { readOnly: true });
      if (uidValidity !== null && String(box.uidValidity) !== String(uidValidity)) lastUid = null;
      uidValidity = String(box.uidValidity);
      if (lastUid == null) {
        // Start: Mails der letzten 10 Minuten nachholen
        const since = Math.floor(Date.now() / 1000) - 600;
        const uids = (await client.search({ gmraw: `after:${since}` }, { uid: true })) || [];
        lastUid = Math.max(0, (box.uidNext || 1) - 1);
        if (uids.length) {
          const msgs = await client.fetchAll(uids, { uid: true, source: true, labels: true, internalDate: true }, { uid: true });
          for (const m of msgs) if (!(m.labels && (m.labels.has('\\Sent') || m.labels.has('\\Draft')))) await handle(m);
        }
      }
      backoff = 2000;
      lastError = null;
      state = t('state.idle');
      log.info(t('gmail.connected', { name, path: folder.path }));
    } catch (e) {
      const msg = e.authenticationFailed || /AUTHENTICATIONFAILED|Invalid credentials/i.test(e.message + (e.responseText || ''))
        ? t('gmail.authFailed')
        : e.message;
      log.warn(`[${name}] ${msg}`);
      lastError = msg;
      try {
        client.close();
      } catch {
        // already closed
      }
      onGone(msg);
    }
  }

  start();
  return {
    // Bei "Nudge": kurzer NOOP zwingt den Server, neue Nachrichten zu melden
    poll: () => client && client.usable && enqueue(async () => { await client.noop(); await processNew(); }),
    status: () => ({ folder: name, state, error: lastError }),
    stop: () => {
      stopped = true;
      if (client) client.logout().catch(() => {});
    },
  };
}

module.exports = { startGmail };
