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

/** Welcher Client ist das? 'extension' | 'phone' | null */
function authenticate(req, cfg, url) {
  const header = req.headers.authorization || '';
  const token = header.startsWith('Bearer ') ? header.slice(7) : req.headers['x-token'] || url.searchParams.get('token');
  if (!token) return null; // never let an empty token match an empty configured token
  // Die Erweiterung darf nur von diesem PC aus und nur als Chrome-Erweiterung zugreifen (keine Webseite kann das vortäuschen)
  if (cfg.tokens.extension && safeEqual(token, cfg.tokens.extension)) {
    const origin = String(req.headers.origin || '');
    if (!isLoopback(req)) return null;
    if (origin && !origin.startsWith('chrome-extension://')) return null;
    return 'extension';
  }
  if (cfg.tokens.phone && safeEqual(token, cfg.tokens.phone)) return 'phone';
  return null;
}

/** Optionale HMAC-Signatur (z. B. App "SMS to URL Forwarder": Header X-Signature = hex(HMAC-SHA256(body))) */
function signatureOk(req, raw, secret) {
  if (!secret) return true;
  const sig = String(req.headers['x-signature'] || '');
  const expected = crypto.createHmac('sha256', secret).update(raw).digest('hex');
  return safeEqual(sig.toLowerCase(), expected);
}

function readBody(req, limit = 64 * 1024) {
  return new Promise((resolve, reject) => {
    let size = 0;
    const chunks = [];
    req.on('data', (c) => {
      size += c.length;
      if (size > limit) {
        reject(new Error(t('server.tooLarge')));
        req.destroy();
      } else chunks.push(c);
    });
    req.on('end', () => resolve(Buffer.concat(chunks)));
    req.on('error', reject);
  });
}

function parseBody(raw) {
  const s = raw.toString('utf8');
  if (!s) return {};
  try {
    return JSON.parse(s);
  } catch {
    // Manche SMS-Weiterleitungs-Apps senden Formulardaten
    return Object.fromEntries(new URLSearchParams(s));
  }
}

function readJson(req, limit = 64 * 1024) {
  return new Promise((resolve, reject) => {
    let size = 0;
    const chunks = [];
    req.on('data', (c) => {
      size += c.length;
      if (size > limit) {
        reject(new Error(t('server.tooLarge')));
        req.destroy();
      } else chunks.push(c);
    });
    req.on('end', () => {
      const raw = Buffer.concat(chunks).toString('utf8');
      if (!raw) return resolve({});
      try {
        resolve(JSON.parse(raw));
      } catch {
        // Manche SMS-Weiterleitungs-Apps senden Formulardaten
        resolve(Object.fromEntries(new URLSearchParams(raw)));
      }
    });
    req.on('error', reject);
  });
}

function send(res, status, body) {
  res.writeHead(status, { 'content-type': 'application/json; charset=utf-8', 'cache-control': 'no-store' });
  res.end(JSON.stringify(body));
}

/** Nimmt die Felder verschiedener SMS-Weiterleitungs-Formate an (eigene App, "SMS to URL Forwarder", Tasker ...). */
function normalizeSms(body) {
  const from = body.from || body.sender || body.phoneNumber || body.address || body.number || body.originatingAddress || '';
  const text = body.text || body.message || body.body || body.msg || body.content || '';
  let ts = body.receivedAt || body.timestamp || body.sentStamp || body.receivedStamp || body.date || Date.now();
  ts = Number(ts) || Date.parse(ts) || Date.now();
  if (ts < 1e12) ts *= 1000; // Sekunden -> Millisekunden
  return { source: 'sms', from: String(from), text: String(text), receivedAt: ts, id: body.id ? String(body.id) : undefined };
}

function publicCode(c) {
  const { id, code, source, from, serviceId, serviceName, domains, autoSubmit, confidence, receivedAt, expiresAt, used, preview } = c;
  return { id, code, source, from, serviceId, serviceName, domains, autoSubmit, confidence, receivedAt, expiresAt, used, preview };
}

/**
 * @param {{cfg:object, store:import('./store').CodeStore, onNudge:(info:object)=>void, status:()=>object, log?:Console}} opts
 */
function startServer({ cfg, store, onNudge, status, log = console }) {
  const server = http.createServer(async (req, res) => {
    const url = new URL(req.url, 'http://localhost');
    try {
      if (req.method === 'GET' && url.pathname === '/health') return send(res, 200, { ok: true });

      if (!originAllowed(req)) return send(res, 403, { error: 'origin not allowed' });
      const client = authenticate(req, cfg, url);
      if (!client) return send(res, 401, { error: 'unauthorized' });
      if (client === 'phone' && url.pathname === '/api/status') return send(res, 403, { error: 'nur Erweiterung' });

      if (req.method === 'POST' && (url.pathname === '/api/sms' || url.pathname === '/sms')) {
        if (client !== 'phone') return send(res, 403, { error: 'nur Handy' });
        const raw = await readBody(req);
        if (!signatureOk(req, raw, cfg.smsHmacSecret)) return send(res, 401, { error: 'Signatur ungültig' });
        const sms = normalizeSms(parseBody(raw));
        if (!sms.text) return send(res, 400, { error: 'text fehlt' });
        const item = ingest(store, sms, log);
        return send(res, 200, { ok: true, code: item ? publicCode(item) : null });
      }

      if (req.method === 'GET' && url.pathname === '/api/codes') {
        return send(res, 200, { codes: store.recent().map(publicCode) });
      }

      // Long-Polling für die Handy-App: wartet bis zu 45 s auf einen neuen Code (kein WebSocket nötig)
      if (req.method === 'GET' && url.pathname === '/api/wait') {
        const since = Number(url.searchParams.get('since')) || 0;
        const fresh = () => store.recent().filter((c) => c.receivedAt > since && !c.used);
        if (fresh().length) return send(res, 200, { codes: fresh().map(publicCode), now: Date.now() });
        let done = false;
        const finish = () => {
          if (done) return;
          done = true;
          store.off('code', onCode);
          clearTimeout(timer);
          send(res, 200, { codes: fresh().map(publicCode), now: Date.now() });
        };
        const onCode = () => setTimeout(finish, 50);
        const timer = setTimeout(finish, 45_000);
        store.on('code', onCode);
        req.on('close', () => {
          done = true;
          store.off('code', onCode);
          clearTimeout(timer);
        });
        return;
      }

      if (req.method === 'POST' && url.pathname === '/api/nudge') {
        const body = await readJson(req);
        onNudge({ client, hostname: String(body.hostname || '') });
        return send(res, 200, { ok: true });
      }

      if (req.method === 'POST' && url.pathname === '/api/used') {
        const body = await readJson(req);
        store.markUsed(String(body.id || ''));
        return send(res, 200, { ok: true });
      }

      if (req.method === 'GET' && url.pathname === '/api/status') {
        return send(res, 200, status());
      }

      return send(res, 404, { error: 'not found' });
    } catch (e) {
      // Only the message: never a request body or message text
      log.error(t('server.error'), e && e.message);
      return send(res, 500, { error: 'internal' });
    }
  });

  // WebSocket: neue Codes in Echtzeit an Erweiterung und Handy
  const wss = new WebSocketServer({ noServer: true, maxPayload: 16 * 1024 });
  server.on('upgrade', (req, socket, head) => {
    const url = new URL(req.url, 'http://localhost');
    if (!originAllowed(req)) {
      socket.write('HTTP/1.1 403 Forbidden\r\n\r\n');
      return socket.destroy();
    }
    const client = url.pathname === '/ws' ? authenticate(req, cfg, url) : null;
    if (!client) {
      socket.write('HTTP/1.1 401 Unauthorized\r\n\r\n');
      return socket.destroy();
    }
    wss.handleUpgrade(req, socket, head, (ws) => {
      ws.client = client;
      ws.isAlive = true;
      ws.on('pong', () => (ws.isAlive = true));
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

  // Tote Verbindungen aufräumen; regelmäßiger Verkehr hält auch den Service Worker der Erweiterung wach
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

  server.listen(cfg.port, cfg.host, () => log.info(t('server.listening', { host: cfg.host, port: server.address().port })));
  return { server, wss, broadcast };
}

module.exports = { startServer, normalizeSms, originAllowed };
