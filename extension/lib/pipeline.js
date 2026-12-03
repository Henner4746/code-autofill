'use strict';

// Gleiche Entscheidungen wie im Companion (services.js, mailauth.js, ingest.js), für Mails, die die
// Erweiterung selbst abruft: Code finden, Dienst/Login-Domains bestimmen, entscheiden, ob automatisch
// abgeschickt werden darf. Läuft im Service Worker (self.CAPipeline) und unter Node (Tests).

(function (root) {
  // Zweistufige öffentliche Endungen (Ausschnitt der Public Suffix List) – reicht für Absender- und Seitendomains
  const TWO_LEVEL = new Set([
    'co.uk', 'org.uk', 'ac.uk', 'gov.uk', 'me.uk', 'ltd.uk', 'plc.uk', 'net.uk',
    'com.au', 'net.au', 'org.au', 'edu.au', 'gov.au',
    'co.jp', 'ne.jp', 'or.jp', 'ac.jp', 'go.jp',
    'com.br', 'net.br', 'org.br', 'gov.br',
    'co.at', 'or.at', 'gv.at', 'ac.at',
    'co.nz', 'org.nz', 'net.nz', 'co.za', 'org.za', 'co.in', 'net.in', 'org.in', 'firm.in',
    'com.mx', 'com.ar', 'com.tr', 'com.cn', 'com.hk', 'com.sg', 'com.tw', 'co.kr', 'or.kr',
    'co.il', 'com.pl', 'com.es', 'com.pt', 'co.id', 'com.my', 'com.ph', 'com.vn', 'co.th',
    // häufige private Endungen, unter denen jeder eine eigene Seite hat
    'github.io', 'gitlab.io', 'pages.dev', 'netlify.app', 'vercel.app', 'web.app', 'firebaseapp.com',
    'herokuapp.com', 'azurewebsites.net', 'cloudfront.net', 'blogspot.com', 'workers.dev',
  ]);

  function registrable(hostOrDomain) {
    if (!hostOrDomain) return null;
    const h = String(hostOrDomain).toLowerCase().trim().replace(/^\.+|\.+$/g, '').replace(/^.*@/, '');
    if (!h || !h.includes('.') || /^[\d.]+$/.test(h) || h.includes(':')) return null;
    const parts = h.split('.');
    if (parts.length >= 3 && TWO_LEVEL.has(parts.slice(-2).join('.'))) return parts.slice(-3).join('.');
    return parts.slice(-2).join('.');
  }

  const FINANCE = new Set(['paypal', 'sparkasse', 'vrbank', 'ing', 'dkb', 'comdirect', 'commerzbank', 'deutschebank', 'n26',
    'revolut', 'trade-republic', 'klarna', 'binance', 'coinbase', 'stripe']);

  const GENERIC_MAILERS = new Set([
    'gmail.com', 'googlemail.com', 'outlook.com', 'hotmail.com', 'live.com', 'yahoo.com', 'gmx.de', 'gmx.net', 'web.de',
    'icloud.com', 'sendgrid.net', 'amazonses.com', 'mailgun.org', 'mandrillapp.com', 'sparkpostmail.com', 'mailchimp.com',
    'mcsv.net', 'postmarkapp.com', 'sendinblue.com', 'brevo.com', 'mailjet.com', 'zendesk.com', 'freshdesk.com',
  ]);

  /** Dienstliste aufbereiten (wie companion/src/services.js) */
  function prepareServices(list) {
    return (list || []).map((s) => ({
      ...s,
      noAuto: s.noAuto ?? FINANCE.has(s.id),
      domains: (s.domains || []).map((d) => d.toLowerCase()),
      mailDomains: (s.mailDomains || []).map((d) => d.toLowerCase()),
    }));
  }

  function byDomain(services, domain) {
    const d = registrable(domain);
    if (!d) return null;
    return services.find((s) => s.domains.includes(d) || s.mailDomains.includes(d)) || null;
  }

  function unique(arr) {
    return [...new Set(arr.filter(Boolean))];
  }

  /** Herkunft einer Mail: nur die echte Absenderdomain zählt, nie der Text */
  function resolveMailOrigin(services, from, originDomain) {
    if (originDomain) {
      const d = registrable(originDomain);
      const svc = byDomain(services, d);
      return { service: svc, domains: unique([d, ...(svc ? svc.domains : [])]) };
    }
    const fromDomain = registrable(String(from || '').split('@').pop());
    if (!fromDomain || GENERIC_MAILERS.has(fromDomain)) return { service: null, domains: [] };
    const svc = byDomain(services, fromDomain);
    if (svc) return { service: svc, domains: unique([...svc.domains, fromDomain]) };
    return { service: null, domains: [fromDomain] };
  }

  /** Oberster Authentication-Results-Header (vom eigenen Mailanbieter gesetzt) bestätigt die Absenderdomain? */
  function senderVerified(authResults, fromDomain) {
    if (!fromDomain || !authResults || !authResults.length) return false;
    const top = String(authResults[0]).toLowerCase();
    const dmarc = /dmarc=pass[^;]*?header\.from=([a-z0-9.-]+)/.exec(top);
    if (dmarc && registrable(dmarc[1]) === fromDomain) return true;
    const re = /dkim=pass[^;]*?header\.(?:d|i)=@?([a-z0-9.-]+)/g;
    let m;
    while ((m = re.exec(top))) if (registrable(m[1]) === fromDomain) return true;
    if (/compauth=pass/.test(top) && /dmarc=(pass|bestguesspass)/.test(top) && top.includes(fromDomain)) return true;
    return false;
  }

  // TAN / Zahlungsfreigaben nie automatisch bestätigen
  const PAYMENT_RE = /(?<![a-z0-9äöüß])(m?tan|pushtan|überweisung|ueberweisung|zahlungsfreigabe|transaktion|transaction|payment|zahlung|auftrag)(?![a-z0-9äöüß])/i;

  function extractor() {
    const x = root.CAExtract;
    if (!x || typeof x.extractCode !== 'function') throw new Error('lib/extract.js nicht geladen');
    return x;
  }

  /** Nur den Code finden (vor dem teuren Nachladen von Kopfzeilen) */
  function findCode(msg) {
    return extractor().extractCode([msg.subject, msg.text].filter(Boolean).join('\n'));
  }

  /**
   * Mail -> Code-Objekt in der Form, die content.js erwartet (oder null).
   * @param {{source:'gmail'|'outlook', id:string, from:string, fromName?:string, subject?:string, text:string,
   *          receivedAt:number, authResults?:string[]|null, spam?:boolean}} msg
   */
  function buildCode(services, msg, found = findCode(msg), ttlMs = 10 * 60 * 1000) {
    if (!found) return null;
    const fullText = [msg.subject, msg.text].filter(Boolean).join('\n');
    const origin = resolveMailOrigin(services, msg.from, found.originDomain);
    const fromDomain = registrable(String(msg.from || '').toLowerCase().split('@').pop());
    const auth = msg.authResults || [];
    // Eigene Sicherheitsmails von Microsoft an Outlook.com tragen intern oft keinen Authentication-Results-Header
    const internalMs = msg.source === 'outlook' && !auth.length && origin.service && origin.service.id === 'microsoft';
    const trusted = origin.domains.length > 0 && !msg.spam && (internalMs || senderVerified(auth, fromDomain));
    const autoSubmit = trusted && !(origin.service && origin.service.noAuto) && !PAYMENT_RE.test(fullText);
    const receivedAt = msg.receivedAt || Date.now();
    return {
      id: `${msg.source}:${msg.id}`,
      code: found.code,
      source: msg.source,
      from: msg.fromName ? `${msg.fromName} <${msg.from}>` : msg.from,
      serviceId: origin.service ? origin.service.id : null,
      serviceName: origin.service ? origin.service.name : null,
      domains: origin.domains,
      autoSubmit,
      // Trust flags for the OS notification: spam or unverified codes are shown masked there
      spam: !!msg.spam,
      verified: trusted,
      confidence: found.confidence,
      preview: (msg.subject || msg.text || '').replace(/\s+/g, ' ').slice(0, 80),
      receivedAt,
      expiresAt: receivedAt + ttlMs,
      used: false,
    };
  }

  const api = { registrable, prepareServices, resolveMailOrigin, senderVerified, findCode, buildCode, PAYMENT_RE };
  root.CAPipeline = api;
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
})(typeof self !== 'undefined' ? self : globalThis);
