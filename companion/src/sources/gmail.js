'use strict';

const { ImapFlow } = require('imapflow');
const { t } = require('../i18n');
const { META_QUERY, readMail } = require('./gmail-body');

/** Sent mails and drafts are in "All Mail" too: they hold no codes for us. */
const isOwn = (m) => !!(m.labels && (m.labels.has('\\Sent') || m.labels.has('\\Draft')));

/** Highest UID IMAP allows (RFC 3501 nz-number). */
const MAX_UID = 4294967295;
// A mail whose text could not be loaded is tried again after RETRY_MS, at most MAX_TRIES times in all
const RETRY_MS = 5000;
const MAX_TRIES = 3;

/**
 * Gmail over IMAP with an app password, push via IDLE.
 * Two connections: "All Mail" (\All, which also has mails that filters send past the inbox)
 * and Spam (\Junk, which "All Mail" does not include). Read-only (EXAMINE): nothing is marked as read.
 */
function startGmail({ user, appPassword, onMessage, log = console, ImapClient = ImapFlow }) {
  const watchers = ['\\All', '\\Junk'].map((specialUse) =>
    watchFolder({ user, pass: appPassword.replace(/\s+/g, ''), specialUse, onMessage, log, ImapClient })
  );
  return {
    nudge: () => watchers.forEach((w) => w.poll()),
    status: () => watchers.map((w) => w.status()),
    stop: () => watchers.forEach((w) => w.stop()),
  };
}

function watchFolder({ user, pass, specialUse, onMessage, log, ImapClient }) {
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
  const failures = new Map(); // uid -> { tries, at: time of the last counted try }
  let retryTimer = null;
  const retrySoon = () => {
    if (retryTimer || stopped) return;
    retryTimer = setTimeout(() => {
      retryTimer = null;
      if (!stopped) enqueue(processNew);
    }, RETRY_MS);
    retryTimer.unref?.();
  };

  async function processNew() {
    if (!client || !client.usable) return;
    const c = client;
    // The lock stays held while the text parts of the new mails are loaded: they need the mailbox open
    const lock = await c.getMailboxLock(c.mailbox.path, { readOnly: true });
    try {
      if (lastUid == null) return;
      // Not "n:*": that always matches the newest message too (RFC 3501), which every nudge and every EXISTS without
      // a new mail then loaded again. A UID range with an upper bound matches only what is there.
      const msgs = await c.fetchAll(`${lastUid + 1}:${MAX_UID}`, META_QUERY, { uid: true });
      for (const m of msgs) {
        if (m.uid <= lastUid) continue;
        if (!isOwn(m)) {
          // A large mail needs a second fetch for its text parts, which can fail (connection reset, Gmail UNAVAILABLE).
          // lastUid then stays before this mail, so it is read again: soon, on the next new mail or after a reconnect.
          // After MAX_TRIES it is skipped, so one broken mail cannot hold back the ones after it.
          try {
            await handle(c, m);
            failures.delete(m.uid);
          } catch (e) {
            // Nudges and new mails also run processNew: a try counts only once per RETRY_MS, so a short outage
            // while the user waits for a code (and nudges) cannot use up all tries within seconds
            const f = failures.get(m.uid) || { tries: 0, at: 0 };
            const now = Date.now();
            const tries = now - f.at >= RETRY_MS ? f.tries + 1 : f.tries;
            if (tries < MAX_TRIES) {
              failures.set(m.uid, { tries, at: tries > f.tries ? now : f.at });
              log.warn(t('gmail.retry', { name, message: e.message }));
              retrySoon();
              return;
            }
            failures.delete(m.uid);
            log.warn(t('gmail.skipped', { name, message: e.message }));
          }
        }
        lastUid = m.uid;
      }
    } finally {
      lock.release();
    }
  }

  // Small mails are fetched whole, large ones only their headers and text parts (text up to 256 KB each, HTML 128 KB), see gmail-body.js
  async function handle(c, m) {
    const mail = await readMail(c, m);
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
    client = new ImapClient({
      host: 'imap.gmail.com',
      port: 993,
      secure: true,
      auth: { user, pass },
      logger: false,
      clientInfo: { name: 'code-autofill', version: '1.0' },
      autoIdleDelay: 500, // the default of 15 s would delay new mails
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
      if (uidValidity !== null && String(box.uidValidity) !== String(uidValidity)) {
        lastUid = null;
        failures.clear();
      }
      uidValidity = String(box.uidValidity);
      if (lastUid == null) {
        // On start: catch up on the mails of the last 10 minutes
        const since = Math.floor(Date.now() / 1000) - 600;
        const uids = (await client.search({ gmraw: `after:${since}` }, { uid: true })) || [];
        // Those mails are read by processNew below, with its retries, instead of being skipped when one fails
        lastUid = uids.length ? Math.min(...uids) - 1 : Math.max(0, (box.uidNext || 1) - 1);
      }
      backoff = 2000;
      lastError = null;
      state = t('state.idle');
      log.info(t('gmail.connected', { name, path: folder.path }));
      // After every (re)connect: the catch-up above, and a mail whose retry came while the connection was down
      enqueue(processNew);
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
    // On a nudge: a quick NOOP makes the server report new messages
    poll: () => client && client.usable && enqueue(async () => { await client.noop(); await processNew(); }),
    status: () => ({ folder: name, state, error: lastError }),
    stop: () => {
      stopped = true;
      clearTimeout(retryTimer);
      if (client) client.logout().catch(() => {});
    },
  };
}

module.exports = { startGmail };
