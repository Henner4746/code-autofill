'use strict';

// The same decisions as in the companion (services.js, mailauth.js, ingest.js), for mail the extension
// fetches itself: find the code, determine the service and login domains, decide whether it may be
// submitted automatically. Runs in the service worker (self.CAPipeline) and under Node (tests).

(function (root) {
  // Domain rules (registrable domain, finance list, TAN words) live in lib/origin.js, the sender check in
  // lib/mailauth.js (generated from companion/src/mailauth.js). Both are loaded before this file.
  function dep(name, file) {
    const m = root[name] || (typeof require === 'function' ? require(file) : null);
    if (!m) throw new Error(`${file} not loaded`);
    return m;
  }
  const originLib = () => dep('CAOrigin', './origin.js');
  const mailAuth = () => dep('CAMailAuth', './mailauth.js');

  const registrable = (hostOrDomain) => originLib().registrableDomain(hostOrDomain);

  const GENERIC_MAILERS = new Set([
    'gmail.com', 'googlemail.com', 'outlook.com', 'hotmail.com', 'live.com', 'yahoo.com', 'gmx.de', 'gmx.net', 'web.de',
    'icloud.com', 'sendgrid.net', 'amazonses.com', 'mailgun.org', 'mandrillapp.com', 'sparkpostmail.com', 'mailchimp.com',
    'mcsv.net', 'postmarkapp.com', 'sendinblue.com', 'brevo.com', 'mailjet.com', 'zendesk.com', 'freshdesk.com',
  ]);

  /** Prepare the service list (like companion/src/services.js) */
  function prepareServices(list) {
    return (list || []).map((s) => ({
      ...s,
      noAuto: s.noAuto ?? originLib().FINANCE.has(s.id),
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

  /** Origin of a mail: only the real sender domain counts, never the text */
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

  /**
   * Does the topmost Authentication-Results header (written by the user's own mail provider) confirm the sender
   * domain? Same token-by-token parser as the companion, so comments or a crafted envelope sender can never
   * pose as "dmarc=pass".
   */
  function senderVerified(authResults, fromDomain) {
    return mailAuth().senderVerified(authResults, fromDomain);
  }

  function extractor() {
    const x = root.CAExtract;
    if (!x || typeof x.extractCode !== 'function') throw new Error('lib/extract.js nicht geladen');
    return x;
  }

  /** Only find the code (before the costly fetch of headers) */
  function findCode(msg) {
    return extractor().extractCode([msg.subject, msg.text].filter(Boolean).join('\n'));
  }

  /**
   * Mail -> code object in the shape content.js expects (or null).
   * @param {{source:'gmail'|'outlook', id:string, from:string, fromName?:string, subject?:string, text:string,
   *          receivedAt:number, authResults?:string[]|null, spam?:boolean}} msg
   */
  function buildCode(services, msg, found = findCode(msg), ttlMs = 10 * 60 * 1000) {
    if (!found) return null;
    const fullText = [msg.subject, msg.text].filter(Boolean).join('\n');
    const origin = resolveMailOrigin(services, msg.from, found.originDomain);
    const fromDomain = registrable(String(msg.from || '').toLowerCase().split('@').pop());
    const auth = msg.authResults || [];
    // Microsoft's own security mails to Outlook.com often carry no Authentication-Results header (internal delivery)
    const internalMs = msg.source === 'outlook' && !auth.length && origin.service && origin.service.id === 'microsoft';
    const trusted = origin.domains.length > 0 && !msg.spam && (internalMs || senderVerified(auth, fromDomain));
    const autoSubmit = trusted && !(origin.service && origin.service.noAuto) && !originLib().PAYMENT_RE.test(fullText);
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

  const api = {
    registrable,
    prepareServices,
    resolveMailOrigin,
    senderVerified,
    findCode,
    buildCode,
    get PAYMENT_RE() {
      return originLib().PAYMENT_RE;
    },
  };
  root.CAPipeline = api;
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
})(typeof self !== 'undefined' ? self : globalThis);
