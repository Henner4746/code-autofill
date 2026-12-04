'use strict';

const http = require('node:http');
const crypto = require('node:crypto');
const { WebSocketServer } = require('ws');
const { ingest } = require('./ingest');
const { t } = require('./i18n');

function safeEqual(a, b) {
  const ab = Buffer.from(String(a || ''));
  const bb = Buffer.from(String(b || ''));
  return ab.length === bb.length && crypto.timingSafeEqual(ab, bb);
}

function isLoopback(req) {
  const a = req.socket.remoteAddress || '';
  return a === '127.0.0.1' || a === '::1' || a === '::ffff:127.0.0.1';
}

/**
 * Browsers always send Origin; the Android app and SMS forwarders send none. Anything that comes from a web page
 * other than the extension itself or a page on this PC is refused, even with a valid token.
 */
function originAllowed(req) {
  const origin = req.headers.origin;
  if (origin === undefined) return true;
  const o = String(origin).toLowerCase();
  if (o.startsWith('chrome-extension://')) return true;
  return /^https?:\/\/(localhost|127\.0\.0\.1|\[::1\])(:\d+)?$/.test(o);
}

/**
 * The request URL, or null when the request target does not parse (e.g. the absolute form "http://["). A throw
 * here would escape the handlers and end the process.
 */
function requestUrl(req) {
  try {
    return new URL(req.url, 'http://localhost');
  } catch {
    return null;
  }
}

/** The token a request carries: Bearer header, then X-Token, then ?token=. */
function requestToken(req, url) {
  const header = req.headers.authorization || '';
  return header.startsWith('Bearer ') ? header.slice(7) : req.headers['x-token'] || url.searchParams.get('token');
}

/** Which client is this? 'extension' | 'phone' | null */
function authenticate(req, cfg, url) {
  const token = requestToken(req, url);
  if (!token) return null; // never let an empty token match an empty configured token
  // The extension may connect only from this PC and only as a Chrome extension (no web page can fake that)
  if (cfg.tokens.extension && safeEqual(token, cfg.tokens.extension)) {
    const origin = String(req.headers.origin || '');
    if (!isLoopback(req)) return null;
    if (origin && !origin.startsWith('chrome-extension://')) return null;
    return 'extension';
  }
  if (cfg.tokens.phone && safeEqual(token, cfg.tokens.phone)) return 'phone';
  return null;
}

/** Optional HMAC signature (e.g. the "SMS to URL Forwarder" app: header X-Signature = hex(HMAC-SHA256(body))) */
function signatureOk(req, raw, secret) {
  if (!secret) return true;
  const sig = String(req.headers['x-signature'] || '');
  const expected = crypto.createHmac('sha256', secret).update(raw).digest('hex');
  return safeEqual(sig.toLowerCase(), expected);
}

function tooLarge() {
  const e = new Error(t('server.tooLarge'));
  e.code = 'too_large';
  return e;
}

const BODY_LIMIT = 64 * 1024;
/** SMS bodies are small: even a 10-part SMS with emoji stays far below 4 KB. */
const SMS_BODY_LIMIT = 4 * 1024;
/** Each token may post this many SMS per minute; more answer 429 rate_limited. */
const SMS_RATE = { limit: 30, windowMs: 60_000 };

/**
 * Reads the body up to `limit` bytes. A larger body is read on and thrown away (so the client still receives
 * the 413 answer instead of a connection reset), up to `limit` + 64 KB; beyond that the connection is cut.
 * A Content-Length above the limit is refused before a single byte is kept.
 */
function readBody(req, limit = BODY_LIMIT) {
  return new Promise((resolve, reject) => {
    const drainLimit = limit + BODY_LIMIT;
    let size = 0;
    let over = Number(req.headers['content-length']) > limit;
    const chunks = [];
    req.on('data', (c) => {
      size += c.length;
      if (size > limit) over = true;
      if (size > drainLimit) {
        reject(tooLarge());
        req.destroy();
      } else if (!over) chunks.push(c);
    });
    req.on('end', () => {
      if (!over) return resolve(Buffer.concat(chunks));
      for (const c of chunks) c.fill(0);
      reject(tooLarge());
    });
    req.on('error', reject);
  });
}

function parseBody(raw) {
  const s = raw.toString('utf8');
  if (!s) return {};
  try {
    return JSON.parse(s);
  } catch {
    // Some SMS forwarding apps send form data
    return Object.fromEntries(new URLSearchParams(s));
  }
}

async function readJson(req, limit = BODY_LIMIT) {
  return parseBody(await readBody(req, limit));
}

/**
 * Sliding-window rate limit per key: at most `limit` hits in any `windowMs`. Keys are SHA-256 hashes, so no
 * token is kept here in clear text.
 * @param {{limit:number, windowMs:number, now?:() => number}} opts
 */
function createRateLimiter({ limit, windowMs, now = Date.now }) {
  /** @type {Map<string, number[]>} hashed key -> hit times, oldest first */
  const hits = new Map();
  const prune = (t) => {
    for (const [k, times] of hits) {
      while (times.length && times[0] <= t - windowMs) times.shift();
      if (!times.length) hits.delete(k);
    }
  };
  return {
    /** Counts one hit. Returns { ok: true } or { ok: false, retryAfter: seconds until the next hit is allowed }. */
    hit(key) {
      const t = now();
      prune(t);
      const k = crypto.createHash('sha256').update(String(key)).digest('base64url');
      const times = hits.get(k) || [];
      if (times.length >= limit) return { ok: false, retryAfter: Math.max(1, Math.ceil((times[0] + windowMs - t) / 1000)) };
      times.push(t);
      hits.set(k, times);
      return { ok: true };
    },
    size: () => hits.size,
  };
}

function send(res, status, body, headers = {}) {
  res.writeHead(status, { 'content-type': 'application/json; charset=utf-8', 'cache-control': 'no-store', ...headers });
  res.end(JSON.stringify(body));
}

/**
 * Every API error is { error: <stable snake_case code>, message: <English text> }. Clients branch on the HTTP
 * status (Android app) or on `error`, never on `message`. The messages are deliberately not localized: they are
 * part of the API, not of the companion's console output.
 */
const ERRORS = {
  missing_text: [400, 'The SMS has no message text.'],
  unauthorized: [401, 'Missing or wrong token.'],
  invalid_signature: [401, 'The X-Signature header is missing or does not match the request body.'],
  origin_not_allowed: [403, 'Requests from this Origin are not allowed.'],
  phone_only: [403, 'Only the phone token may use this endpoint.'],
  extension_only: [403, 'Only the extension token may use this endpoint.'],
  not_found: [404, 'Unknown path or method.'],
  code_not_found: [404, 'No unexpired code has this id.'],
  too_large: [413, 'The request body is too large (SMS: 4 KB, other requests: 64 KB).'],
  rate_limited: [429, 'Too many SMS for this token: at most 30 per minute.'],
  internal: [500, 'Internal error.'],
};

function fail(res, error, headers = {}) {
  const [status, message] = ERRORS[error] || ERRORS.internal;
  return send(res, status, { error: ERRORS[error] ? error : 'internal', message }, headers);
}

/** /api/codes/<id>/used -> id, or null for any other path */
function usedPathId(pathname) {
  const m = /^\/api\/codes\/([^/]+)\/used$/.exec(pathname);
  if (!m) return null;
  try {
    return decodeURIComponent(m[1]);
  } catch {
    return null;
  }
}

/** Accepts the fields of various SMS forwarding formats (our own app, "SMS to URL Forwarder", Tasker ...). */
function normalizeSms(body) {
  const from = body.from || body.sender || body.phoneNumber || body.address || body.number || body.originatingAddress || '';
  const text = body.text || body.message || body.body || body.msg || body.content || '';
  let ts = body.receivedAt || body.timestamp || body.sentStamp || body.receivedStamp || body.date || Date.now();
  ts = Number(ts) || Date.parse(ts) || Date.now();
  if (ts < 1e12) ts *= 1000; // seconds -> milliseconds
  return { source: 'sms', from: String(from), text: String(text), receivedAt: ts, id: body.id ? String(body.id) : undefined };
}

/** What clients see of a code. No message text: not the SMS or mail body, not the subject. */
function publicCode(c) {
  const { id, code, source, from, serviceId, serviceName, domains, autoSubmit, finance, confidence, receivedAt, expiresAt, used } = c;
  return { id, code, source, from, serviceId, serviceName, domains, autoSubmit, finance, confidence, receivedAt, expiresAt, used };
}

/**
 * @param {{cfg:object, store:import('./store').CodeStore, onNudge:(info:object)=>void, status:()=>object, log?:Console}} opts
 */
function startServer({ cfg, store, onNudge, status, log = console, now = Date.now }) {
  const smsLimiter = createRateLimiter({ ...SMS_RATE, now });
  const server = http.createServer(async (req, res) => {
    const url = requestUrl(req);
    try {
      if (!url) return fail(res, 'not_found');
      if (req.method === 'GET' && url.pathname === '/health') return send(res, 200, { ok: true });

      if (!originAllowed(req)) return fail(res, 'origin_not_allowed');
      const client = authenticate(req, cfg, url);
      if (!client) return fail(res, 'unauthorized');
      if (client === 'phone' && url.pathname === '/api/status') return fail(res, 'extension_only');

      if (req.method === 'POST' && (url.pathname === '/api/sms' || url.pathname === '/sms')) {
        if (client !== 'phone') return fail(res, 'phone_only');
        const limit = smsLimiter.hit(requestToken(req, url));
        if (!limit.ok) {
          req.resume(); // throw the body away unread
          return fail(res, 'rate_limited', { 'retry-after': String(limit.retryAfter) });
        }
        const raw = await readBody(req, SMS_BODY_LIMIT);
        if (!signatureOk(req, raw, cfg.smsHmacSecret)) return fail(res, 'invalid_signature');
        const sms = normalizeSms(parseBody(raw));
        raw.fill(0);
        if (!sms.text) return fail(res, 'missing_text');
        // ingest() keeps only code, sender and service; the SMS text is dropped right here
        const item = ingest(store, sms, log);
        sms.text = '';
        return send(res, 200, { ok: true, code: item ? publicCode(item) : null });
      }

      if (req.method === 'GET' && url.pathname === '/api/codes') {
        return send(res, 200, { codes: store.recent().map(publicCode) });
      }

      // Long polling for the phone app: waits up to 45 s for a new code (no WebSocket needed).
      // `events` carries the same { type: 'used', id } events as the WebSocket for codes marked used after
      // `since`; clients that only read `codes` and `now` keep working unchanged.
      if (req.method === 'GET' && url.pathname === '/api/wait') {
        const since = Number(url.searchParams.get('since')) || 0;
        // `after` (newer clients): the `now` of the previous answer. Codes are then compared by the time they reached
        // the store. The older `since` compares the mail's or SMS's own time, which can be seconds before the code
        // was ingested, so a client that polled in between could miss it; it is kept for clients that send it.
        const afterParam = url.searchParams.get('after');
        const after = afterParam == null ? null : Number(afterParam) || 0;
        // With `after`, `>=`: something added in the same millisecond as the previous `now`, but after that answer, is
        // sent rather than lost; something sent twice is harmless (clients key codes and events by id).
        const isNew = (c) => (after == null ? c.receivedAt > since : c.addedAt >= after);
        const usedNew = (c) => (after == null ? c.usedAt > since : c.usedAt >= after);
        const snapshot = () => {
          // `now` is taken first, so nothing that happens after it can be skipped by the next request
          const now = Date.now();
          const all = store.recent();
          return {
            codes: all.filter((c) => isNew(c) && !c.used).map(publicCode),
            events: all.filter((c) => c.used && usedNew(c)).map((c) => ({ type: 'used', id: c.id })),
            now,
          };
        };
        const first = snapshot();
        if (first.codes.length || first.events.length) return send(res, 200, first);
        let done = false;
        const stop = () => {
          done = true;
          store.off('code', onChange);
          store.off('used', onChange);
          clearTimeout(timer);
        };
        const finish = () => {
          if (done) return;
          stop();
          send(res, 200, snapshot());
        };
        // setImmediate still batches events emitted in the same loop turn (e.g. code + used)
        // without a timer: a 50 ms timeout (about 62 ms with Windows timer granularity, and
        // never under 15.6 ms there) only delayed codes for the phone.
        const onChange = () => setImmediate(finish);
        const timer = setTimeout(finish, 45_000);
        store.on('code', onChange);
        store.on('used', onChange);
        req.on('close', stop);
        return;
      }

      // Mark one code used. Idempotent; the first call broadcasts { type: 'used', id } to every client.
      const usedId = req.method === 'POST' ? usedPathId(url.pathname) : null;
      if (usedId !== null) {
        const item = store.markUsed(usedId);
        if (!item) return fail(res, 'code_not_found');
        return send(res, 200, { ok: true, code: publicCode(item) });
      }

      if (req.method === 'POST' && url.pathname === '/api/nudge') {
        const body = await readJson(req);
        onNudge({ client, hostname: String(body.hostname || '') });
        return send(res, 200, { ok: true });
      }

      // Legacy form of POST /api/codes/:id/used, kept for older clients: always answers ok, also for unknown ids
      if (req.method === 'POST' && url.pathname === '/api/used') {
        const body = await readJson(req);
        store.markUsed(String(body.id || ''));
        return send(res, 200, { ok: true });
      }

      if (req.method === 'GET' && url.pathname === '/api/status') {
        return send(res, 200, status());
      }

      return fail(res, 'not_found');
    } catch (e) {
      // Only the message: never a request body or message text
      log.error(t('server.error'), e && e.message);
      if (res.headersSent || res.destroyed) return;
      if (e && e.code === 'too_large') return fail(res, 'too_large', { connection: 'close' });
      return fail(res, 'internal');
    }
  });

  // WebSocket: new codes in real time to the extension and the phone
  const wss = new WebSocketServer({ noServer: true, maxPayload: 16 * 1024 });
  server.on('upgrade', (req, socket, head) => {
    const url = requestUrl(req);
    if (!originAllowed(req)) {
      socket.write('HTTP/1.1 403 Forbidden\r\n\r\n');
      return socket.destroy();
    }
    const client = url && url.pathname === '/ws' ? authenticate(req, cfg, url) : null;
    if (!client) {
      socket.write('HTTP/1.1 401 Unauthorized\r\n\r\n');
      return socket.destroy();
    }
    wss.handleUpgrade(req, socket, head, (ws) => {
      ws.client = client;
      ws.isAlive = true;
      ws.on('pong', () => (ws.isAlive = true));
      // ws closes the connection itself (e.g. 1009 for a message over maxPayload) and then emits 'error': without a
      // listener that error would be thrown and end the process. Only the message is logged, never the payload.
      ws.on('error', (e) => log.warn(t('server.wsError', { client, message: e && e.message })));
      ws.on('message', (data) => {
        let msg;
        try {
          msg = JSON.parse(String(data));
        } catch {
          return;
        }
        if (msg.type === 'nudge') onNudge({ client, hostname: String(msg.hostname || '') });
        else if (msg.type === 'used') store.markUsed(String(msg.id || ''));
        else if (msg.type === 'ping') ws.send(JSON.stringify({ type: 'pong' }));
      });
      ws.send(JSON.stringify({ type: 'hello', client, codes: store.recent().map(publicCode) }));
      log.info(t('server.wsConnected', { client }));
      ws.on('close', () => log.info(t('server.wsDisconnected', { client })));
    });
  });

  const broadcast = (payload) => {
    const data = JSON.stringify(payload);
    for (const ws of wss.clients) if (ws.readyState === 1) ws.send(data);
  };
  store.on('code', (c) => broadcast({ type: 'code', code: publicCode(c) }));
  store.on('used', (c) => broadcast({ type: 'used', id: c.id }));

  // Clean up dead connections; the regular traffic also keeps the extension's service worker awake
  setInterval(() => {
    for (const ws of wss.clients) {
      if (!ws.isAlive) {
        ws.terminate();
        continue;
      }
      ws.isAlive = false;
      ws.ping();
    }
  }, 20_000).unref();

  // A second instance (or another program) on the port: one clear line instead of a stack trace
  server.on('error', (e) => {
    if (e.code !== 'EADDRINUSE') throw e;
    log.error(t('server.portInUse', { port: cfg.port }));
    process.exit(1);
  });
  server.listen(cfg.port, cfg.host, () => log.info(t('server.listening', { host: cfg.host, port: server.address().port })));
  return { server, wss, broadcast };
}

module.exports = { startServer, normalizeSms, originAllowed, createRateLimiter, publicCode, ERRORS, SMS_BODY_LIMIT, SMS_RATE };
