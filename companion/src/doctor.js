'use strict';

// npm run doctor: read-only self-check of the companion. One line per check, "OK", "WARN" or "FAIL", with a fix
// hint under every line that is not OK. Exits 1 when any check fails.
//
// The doctor changes nothing: it creates no file, writes no config, generates no token, signs in nowhere and
// refreshes no token. It never prints a token, password or other secret (at most "present"). It works while the
// companion runs: the port check only asks GET /health.

const fs = require('node:fs');
const path = require('node:path');
const tls = require('node:tls');
const http = require('node:http');
const { execFile } = require('node:child_process');
const config = require('./config');
const { t } = require('./i18n');

const APP_NAME = 'Codehop';
const MIN_NODE_MAJOR = 22;
const TASK_NAME = 'Codehop';
const LEGACY_TASK_NAME = 'Code Autofill';
const FIREWALL_RULE = 'Codehop companion';
const LEGACY_FIREWALL_RULE = 'Code Autofill';
const GMAIL_HOST = 'imap.gmail.com';
const GRAPH_HOST = 'graph.microsoft.com';
const TIMEOUT_MS = 4000;

const STATUS = { ok: 'OK', warn: 'WARN', fail: 'FAIL' };

/** @typedef {{status:'ok'|'warn'|'fail', text:string, hint?:string}} Result */

/** @returns {Result} */
const ok = (text) => ({ status: 'ok', text });
/** @returns {Result} */
const warn = (text, hint) => ({ status: 'warn', text, hint });
/** @returns {Result} */
const fail = (text, hint) => ({ status: 'fail', text, hint });

// ---- pure helpers (unit tested) -----------------------------------------------------------------------------

/** One check as printed: status word padded to one column, the hint indented below it. */
function formatResult(r) {
  const head = `${STATUS[r.status].padEnd(4)}  ${r.text}`;
  return r.hint && r.status !== 'ok' ? `${head}\n      ${t('doctor.hint', { hint: r.hint })}` : head;
}

/** Counts per status; exit code 1 when any check failed. */
function summarize(results) {
  const n = { ok: 0, warn: 0, fail: 0 };
  for (const r of results) n[r.status]++;
  return { ...n, exitCode: n.fail ? 1 : 0 };
}

function formatReport(results) {
  const s = summarize(results);
  return [t('doctor.title', { app: APP_NAME }), '', ...results.map(formatResult), '', t('doctor.summary', s)].join('\n');
}

/** @returns {Result} */
function checkNode(version) {
  const major = Number(String(version).split('.')[0]);
  return major >= MIN_NODE_MAJOR
    ? ok(t('doctor.node.ok', { version }))
    : fail(t('doctor.node.old', { version, min: MIN_NODE_MAJOR }), t('doctor.node.hint', { min: MIN_NODE_MAJOR }));
}

/**
 * Parses config.json text the way the companion does (defaults merged in), without writing anything back.
 * @returns {{cfg:object|null, result:Result}}
 */
function checkConfig(raw, file = config.CONFIG_PATH) {
  if (raw == null) return { cfg: null, result: fail(t('doctor.config.missing', { path: file }), t('doctor.config.missingHint')) };
  let user;
  try {
    user = JSON.parse(raw);
    if (!user || typeof user !== 'object' || Array.isArray(user)) throw new Error('not an object');
  } catch {
    return { cfg: null, result: fail(t('doctor.config.invalid', { path: file }), t('doctor.config.invalidHint')) };
  }
  const cfg = config.deepMerge(config.DEFAULTS, user);
  if (!Number.isInteger(cfg.port) || cfg.port < 1 || cfg.port > 65535) {
    return { cfg: null, result: fail(t('doctor.config.badPort', { port: String(cfg.port) }), t('doctor.config.badPortHint')) };
  }
  return { cfg, result: ok(t('doctor.config.ok', { path: file })) };
}

/** @returns {Result[]} Presence only: a token value is never part of a result. */
function checkTokens(cfg) {
  const tokens = (cfg && cfg.tokens) || {};
  return [
    tokens.extension ? ok(t('doctor.token.extensionOk')) : fail(t('doctor.token.extensionMissing'), t('doctor.token.hint')),
    tokens.phone ? ok(t('doctor.token.phoneOk')) : warn(t('doctor.token.phoneMissing'), t('doctor.token.hint')),
  ];
}

function isLoopbackHost(host) {
  return ['127.0.0.1', 'localhost', '::1'].includes(String(host).toLowerCase());
}

/** Address /health is asked on: a wildcard bind is reachable on loopback. */
function probeHost(host) {
  return ['0.0.0.0', '::', ''].includes(String(host || '')) ? '127.0.0.1' : String(host);
}

/**
 * Local addresses that listen on `port`, from `netstat -an` output. A listening TCP socket has the foreign address
 * "0.0.0.0:0" or "[::]:0"; the state column is localized ("LISTENING", "ABHÖREN") and is therefore not read.
 */
function listeningAddresses(netstatOutput, port) {
  const out = new Set();
  for (const line of String(netstatOutput || '').split(/\r?\n/)) {
    const cols = line.trim().split(/\s+/);
    if (cols.length < 3 || cols[0].toUpperCase() !== 'TCP') continue;
    const [local, foreign] = [cols[1], cols[2]];
    if (foreign !== '0.0.0.0:0' && foreign !== '[::]:0' && foreign !== '*:*') continue;
    const i = local.lastIndexOf(':');
    if (i < 0 || local.slice(i + 1) !== String(port)) continue;
    out.add(local.slice(0, i).replace(/^\[(.*)\]$/, '$1'));
  }
  return [...out];
}

/** Does a listening address match the configured host? 0.0.0.0 and :: both mean "every interface". */
function bindMatches(addresses, host) {
  const want = String(host || '0.0.0.0');
  if (want === '0.0.0.0' || want === '::') return addresses.some((a) => a === '0.0.0.0' || a === '::');
  if (want === 'localhost') return addresses.some((a) => a === '127.0.0.1' || a === '::1');
  return addresses.includes(want);
}

// ---- probes (replaced by fakes in the tests) ----------------------------------------------------------------

function run(file, args) {
  return new Promise((resolve) => {
    execFile(file, args, { windowsHide: true, timeout: 15_000 }, (err, stdout) =>
      resolve({ code: err ? (typeof err.code === 'number' ? err.code : 1) : 0, stdout: String(stdout || '') })
    );
  });
}

/** DPAPI decryption of one file in the data dir, read-only. Returns the plain text, or null if the file is missing. */
async function decryptFile(file) {
  const full = path.join(config.DATA_DIR, file);
  if (!fs.existsSync(full)) return null;
  const data = fs.readFileSync(full);
  if (!data.length) return '';
  // The native DPAPI addon that @azure/msal-node-extensions ships: unprotectData() only reads. Its persistence
  // classes are not used here because they create and chmod the cache file.
  const ext = path.dirname(require.resolve('@azure/msal-node-extensions'));
  const dpapi = require(path.join(ext, '..', 'bin', process.arch, 'dpapi.node'));
  return dpapi.unprotectData(data, null, 'CurrentUser').toString('utf8');
}

function health(host, port) {
  return new Promise((resolve) => {
    const req = http.get({ host, port, path: '/health', timeout: TIMEOUT_MS }, (res) => {
      let body = '';
      res.on('data', (c) => (body += c));
      res.on('end', () => {
        try {
          resolve(res.statusCode === 200 && JSON.parse(body).ok === true);
        } catch {
          resolve(false);
        }
      });
    });
    req.on('timeout', () => req.destroy());
    req.on('error', () => resolve(false));
  });
}

/**
 * Waits for the IMAP greeting on a connected socket, then closes it: true for "* OK", false for anything else,
 * a timeout, an error or a close without a greeting (which otherwise left the doctor waiting with no report).
 */
function imapGreeting(socket) {
  return new Promise((resolve) => {
    const done = (v) => {
      socket.destroy();
      resolve(v);
    };
    socket.once('data', (d) => done(/^\* OK/i.test(String(d))));
    socket.on('timeout', () => done(false));
    socket.on('error', () => done(false));
    socket.on('close', () => done(false));
  });
}

/** TLS handshake plus the IMAP greeting, then the connection is closed. No sign-in. */
function imapReachable(host, port = 993) {
  return imapGreeting(tls.connect({ host, port, servername: host, timeout: TIMEOUT_MS }));
}

/** TLS handshake with a valid certificate is enough to call a host reachable. No request is sent. */
function tlsReachable(host, port = 443) {
  return new Promise((resolve) => {
    const socket = tls.connect({ host, port, servername: host, timeout: TIMEOUT_MS }, () => {
      socket.destroy();
      resolve(true);
    });
    socket.on('timeout', () => (socket.destroy(), resolve(false)));
    socket.on('error', () => resolve(false));
  });
}

async function taskExists(name) {
  return (await run('schtasks.exe', ['/Query', '/TN', name])).code === 0;
}

/** Counts of firewall rules with this display name: { count, enabled }, or null when the query failed. */
async function firewallRule(name) {
  if (!/^[\w .-]+$/.test(name)) return null;
  const ps =
    `$r = @(Get-NetFirewallRule -DisplayName '${name}' -ErrorAction SilentlyContinue); ` +
    "[pscustomobject]@{ count = $r.Count; enabled = @($r | Where-Object { [string]$_.Enabled -eq 'True' }).Count } | ConvertTo-Json -Compress";
  const r = await run('powershell.exe', ['-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-Command', ps]);
  if (r.code !== 0) return null;
  try {
    const o = JSON.parse(r.stdout.trim());
    return { count: Number(o.count) || 0, enabled: Number(o.enabled) || 0 };
  } catch {
    return null;
  }
}

const defaultProbes = {
  platform: process.platform,
  nodeVersion: process.versions.node,
  readConfig: () => (fs.existsSync(config.CONFIG_PATH) ? fs.readFileSync(config.CONFIG_PATH, 'utf8') : null),
  decryptFile,
  health,
  netstat: async () => (await run('netstat.exe', ['-an'])).stdout,
  taskExists,
  firewallRule,
  imapReachable,
  tlsReachable,
};

// ---- checks -------------------------------------------------------------------------------------------------

/** @returns {Promise<Result>} */
async function checkSecrets(cfg, p) {
  if (p.platform !== 'win32') return warn(t('doctor.windowsOnly', { check: 'DPAPI' }));
  let raw;
  try {
    raw = await p.decryptFile('secrets.bin');
  } catch {
    return fail(t('doctor.secrets.fail'), t('doctor.secrets.failHint'));
  }
  if (raw == null) {
    return cfg.gmail.enabled ? fail(t('doctor.secrets.missing'), t('doctor.gmail.hint')) : ok(t('doctor.secrets.none'));
  }
  try {
    JSON.parse(raw || '{}');
  } catch {
    return fail(t('doctor.secrets.fail'), t('doctor.secrets.failHint'));
  }
  return ok(t('doctor.secrets.ok'));
}

/** @returns {Promise<Result>} */
async function checkGmail(cfg, p) {
  if (!cfg.gmail.enabled) return ok(t('doctor.gmail.off'));
  let hasPassword = false;
  try {
    hasPassword = !!JSON.parse((await p.decryptFile('secrets.bin')) || '{}').gmailAppPassword;
  } catch {
    // reported by the DPAPI check
  }
  if (!cfg.gmail.user || !hasPassword) return fail(t('doctor.gmail.incomplete'), t('doctor.gmail.hint'));
  return (await p.imapReachable(GMAIL_HOST))
    ? ok(t('doctor.gmail.ok', { host: GMAIL_HOST }))
    : fail(t('doctor.unreachable', { host: `${GMAIL_HOST}:993` }), t('doctor.unreachableHint'));
}

/** @returns {Promise<Result>} */
async function checkOutlook(cfg, p) {
  if (!cfg.outlook.enabled) return ok(t('doctor.outlook.off'));
  if (!/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(String(cfg.outlook.clientId || ''))) {
    return fail(t('doctor.outlook.noClient'), t('doctor.outlook.hint'));
  }
  if (p.platform === 'win32') {
    let signedIn = false;
    try {
      const cache = JSON.parse((await p.decryptFile('msal-cache.bin')) || '{}');
      signedIn = Object.keys(cache.Account || {}).length > 0 && Object.keys(cache.RefreshToken || {}).length > 0;
    } catch {
      // unreadable cache = not signed in
    }
    if (!signedIn) return fail(t('doctor.outlook.notSignedIn'), t('doctor.outlook.hint'));
  }
  return (await p.tlsReachable(GRAPH_HOST))
    ? ok(t('doctor.outlook.ok', { host: GRAPH_HOST }))
    : fail(t('doctor.unreachable', { host: GRAPH_HOST }), t('doctor.unreachableHint'));
}

/** @returns {Promise<Result>} */
async function checkPort(cfg, p) {
  const answers = await p.health(probeHost(cfg.host), cfg.port);
  let addresses = null;
  if (p.platform === 'win32') {
    try {
      addresses = listeningAddresses(await p.netstat(), cfg.port);
    } catch {
      addresses = null;
    }
  }
  if (!answers) {
    if (addresses && addresses.length) return fail(t('doctor.port.foreign', { port: cfg.port }), t('doctor.port.foreignHint'));
    return fail(t('doctor.port.down', { port: cfg.port }), t('doctor.port.downHint'));
  }
  const scope = t(isLoopbackHost(cfg.host) ? 'doctor.port.scopeLocal' : 'doctor.port.scopeLan');
  if (addresses && addresses.length && !bindMatches(addresses, cfg.host)) {
    return warn(t('doctor.port.mismatch', { actual: addresses.join(', '), host: cfg.host }), t('doctor.port.mismatchHint'));
  }
  return ok(t('doctor.port.ok', { host: cfg.host, port: cfg.port, scope }));
}

/** @returns {Promise<Result[]>} */
async function checkTasks(p) {
  if (p.platform !== 'win32') return [warn(t('doctor.windowsOnly', { check: t('doctor.task.check') }))];
  const [current, legacy] = await Promise.all([p.taskExists(TASK_NAME), p.taskExists(LEGACY_TASK_NAME)]);
  return [
    current ? ok(t('doctor.task.ok', { name: TASK_NAME })) : warn(t('doctor.task.missing', { name: TASK_NAME }), t('doctor.task.missingHint')),
    legacy
      ? warn(t('doctor.task.legacyPresent', { name: LEGACY_TASK_NAME }), t('doctor.task.legacyHint', { name: TASK_NAME }))
      : ok(t('doctor.task.legacyGone', { name: LEGACY_TASK_NAME })),
  ];
}

/** @returns {Promise<Result>} */
async function checkFirewall(cfg, p) {
  if (isLoopbackHost(cfg.host)) return ok(t('doctor.firewall.local', { host: cfg.host }));
  if (p.platform !== 'win32') return warn(t('doctor.windowsOnly', { check: t('doctor.firewall.check') }));
  const [current, legacy] = await Promise.all([p.firewallRule(FIREWALL_RULE), p.firewallRule(LEGACY_FIREWALL_RULE)]);
  if (!current || !legacy) return warn(t('doctor.firewall.unknown'));
  const add = t('doctor.firewall.addHint', { name: FIREWALL_RULE, port: cfg.port });
  if (current.enabled) {
    return legacy.count
      ? warn(t('doctor.firewall.legacyToo', { name: FIREWALL_RULE, legacy: LEGACY_FIREWALL_RULE }), t('doctor.firewall.legacyHint', { name: FIREWALL_RULE }))
      : ok(t('doctor.firewall.ok', { name: FIREWALL_RULE }));
  }
  if (current.count) return warn(t('doctor.firewall.disabled', { name: FIREWALL_RULE }), t('doctor.firewall.disabledHint'));
  if (legacy.count) return warn(t('doctor.firewall.legacy', { legacy: LEGACY_FIREWALL_RULE }), t('doctor.firewall.legacyHint', { name: FIREWALL_RULE }));
  return warn(t('doctor.firewall.missing', { name: FIREWALL_RULE }), add);
}

/**
 * Runs every check. Checks that need the configuration are skipped when it is missing or broken.
 * @param {Partial<typeof defaultProbes>} [probes]
 * @returns {Promise<Result[]>}
 */
async function runChecks(probes = {}) {
  const p = { ...defaultProbes, ...probes };
  const results = [checkNode(p.nodeVersion)];
  let checked;
  try {
    checked = checkConfig(p.readConfig());
  } catch {
    // unreadable file (permissions, locked): same advice as for broken JSON
    checked = { cfg: null, result: fail(t('doctor.config.invalid', { path: config.CONFIG_PATH }), t('doctor.config.invalidHint')) };
  }
  const { cfg, result } = checked;
  results.push(result);
  if (!cfg) return results;
  results.push(...checkTokens(cfg));
  const [secrets, gmail, outlook, port, tasks, firewall] = await Promise.all([
    checkSecrets(cfg, p),
    checkGmail(cfg, p),
    checkOutlook(cfg, p),
    checkPort(cfg, p),
    checkTasks(p),
    checkFirewall(cfg, p),
  ]);
  results.push(secrets, gmail, outlook, port, ...tasks, firewall);
  return results;
}

async function main() {
  const results = await runChecks();
  console.log(formatReport(results));
  process.exitCode = summarize(results).exitCode;
}

if (require.main === module) {
  main().catch((e) => {
    console.error(t('doctor.crashed'), e && e.message);
    process.exitCode = 1;
  });
}

module.exports = {
  runChecks,
  formatResult,
  formatReport,
  summarize,
  checkNode,
  checkConfig,
  checkTokens,
  listeningAddresses,
  bindMatches,
  probeHost,
  imapGreeting,
  STATUS,
};
