'use strict';

const config = require('./config');
const { CodeStore } = require('./store');
const { startServer } = require('./server');
const { ingest } = require('./ingest');
const { t, timeLocale } = require('./i18n');

const now = () => new Date().toLocaleTimeString(timeLocale());
const log = {
  info: (...a) => console.log(now(), ...a),
  warn: (...a) => console.warn(now(), ...a),
  error: (...a) => console.error(now(), ...a),
};

async function main() {
  const cfg = config.load();
  // The DPAPI secrets (and the native modules behind them) are loaded only when Gmail needs its app password
  const gmailWanted = cfg.gmail.enabled && cfg.gmail.user;
  const secrets = gmailWanted ? await require('./secrets').readSecrets() : {};
  const store = new CodeStore();
  store.setMaxListeners(100);

  const onMessage = (msg) => {
    try {
      ingest(store, msg, log);
    } catch (e) {
      // Only the message: a stack or error object must never drag message text into the log
      log.error(t('index.ingestError'), e && e.message);
    }
  };

  const sources = [];
  if (gmailWanted && secrets.gmailAppPassword) {
    const { startGmail } = require('./sources/gmail');
    sources.push(startGmail({ user: cfg.gmail.user, appPassword: secrets.gmailAppPassword, onMessage, log }));
  } else log.info(t('index.gmailNotSetUp'));

  if (cfg.outlook.enabled && cfg.outlook.clientId) {
    const { startOutlook } = require('./sources/outlook');
    sources.push(startOutlook({ clientId: cfg.outlook.clientId, pollSeconds: cfg.outlook.pollSeconds, burst: cfg.burst, onMessage, log }));
  } else log.info(t('index.outlookNotSetUp'));

  let lastNudge = 0;
  const onNudge = ({ hostname }) => {
    if (Date.now() - lastNudge < 2000) return;
    lastNudge = Date.now();
    log.info(t('index.nudge', { host: hostname || '?' }));
    for (const s of sources) s.nudge();
  };

  const status = () => ({
    sources: sources.flatMap((s) => [].concat(s.status())),
    codes: store.recent().length,
  });

  startServer({ cfg, store, onNudge, status, log });
  log.info(t('index.config', { path: config.CONFIG_PATH }));

  const shutdown = () => {
    for (const s of sources) s.stop();
    process.exit(0);
  };
  process.on('SIGINT', shutdown);
  process.on('SIGTERM', shutdown);
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
