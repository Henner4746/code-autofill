'use strict';

const config = require('./config');
const { readSecrets } = require('./secrets');
const { CodeStore } = require('./store');
const { startServer } = require('./server');
const { ingest } = require('./ingest');

const log = {
  info: (...a) => console.log(new Date().toLocaleTimeString('de-DE'), ...a),
  warn: (...a) => console.warn(new Date().toLocaleTimeString('de-DE'), ...a),
  error: (...a) => console.error(new Date().toLocaleTimeString('de-DE'), ...a),
};

async function main() {
  const cfg = config.load();
  const secrets = await readSecrets();
  const store = new CodeStore();
  store.setMaxListeners(100);

  const onMessage = (msg) => {
    try {
      ingest(store, msg, log);
    } catch (e) {
      log.error('[ingest]', e);
    }
  };

  const sources = [];
  if (cfg.gmail.enabled && cfg.gmail.user && secrets.gmailAppPassword) {
    const { startGmail } = require('./sources/gmail');
    sources.push(startGmail({ user: cfg.gmail.user, appPassword: secrets.gmailAppPassword, onMessage, log }));
  } else log.info('[gmail] nicht eingerichtet');

  if (cfg.outlook.enabled && cfg.outlook.clientId) {
    const { startOutlook } = require('./sources/outlook');
    sources.push(startOutlook({ clientId: cfg.outlook.clientId, pollSeconds: cfg.outlook.pollSeconds, burst: cfg.burst, onMessage, log }));
  } else log.info('[outlook] nicht eingerichtet');

  let lastNudge = 0;
  const onNudge = ({ hostname }) => {
    if (Date.now() - lastNudge < 2000) return;
    lastNudge = Date.now();
    log.info(`[nudge] Code-Feld auf ${hostname || '?'} – Postfächer werden jetzt schnell abgefragt`);
    for (const s of sources) s.nudge();
  };

  const status = () => ({
    sources: sources.flatMap((s) => [].concat(s.status())),
    codes: store.recent().length,
  });

  startServer({ cfg, store, onNudge, status, log });
  log.info(`Konfiguration: ${config.CONFIG_PATH}`);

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
