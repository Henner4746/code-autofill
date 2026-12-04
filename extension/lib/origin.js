'use strict';

// Origin binding for codes: which page a code belongs to, whether it may be filled in and submitted on
// its own, and when it is shown masked. Pure functions without DOM access, shared by the content script
// (loaded before content.js through the manifest), the service worker (importScripts) and the Node tests.
// Sets self.CAOrigin.

(function (root) {
  // Two-level public suffixes (an excerpt of the Public Suffix List), enough for sender and page domains
  const TWO_LEVEL = new Set([
    'co.uk', 'org.uk', 'ac.uk', 'gov.uk', 'me.uk', 'ltd.uk', 'plc.uk', 'net.uk',
    'com.au', 'net.au', 'org.au', 'edu.au', 'gov.au',
    'co.jp', 'ne.jp', 'or.jp', 'ac.jp', 'go.jp',
    'com.br', 'net.br', 'org.br', 'gov.br',
    'co.at', 'or.at', 'gv.at', 'ac.at',
    'co.nz', 'org.nz', 'net.nz', 'co.za', 'org.za', 'co.in', 'net.in', 'org.in', 'firm.in',
    'com.mx', 'com.ar', 'com.tr', 'com.cn', 'com.hk', 'com.sg', 'com.tw', 'co.kr', 'or.kr',
    'co.il', 'com.pl', 'com.es', 'com.pt', 'co.id', 'com.my', 'com.ph', 'com.vn', 'co.th',
    // common private suffixes under which anyone can run their own site
    'github.io', 'gitlab.io', 'pages.dev', 'netlify.app', 'vercel.app', 'web.app', 'firebaseapp.com',
    'herokuapp.com', 'azurewebsites.net', 'cloudfront.net', 'blogspot.com', 'workers.dev',
  ]);

  // Banks and payment services: their codes often confirm transfers, so they are never submitted on their own
  const FINANCE = new Set(['paypal', 'sparkasse', 'vrbank', 'ing', 'dkb', 'comdirect', 'commerzbank', 'deutschebank', 'n26',
    'revolut', 'trade-republic', 'klarna', 'binance', 'coinbase', 'stripe']);

  // TAN / payment approvals are never confirmed automatically
  const PAYMENT_RE = /(?<![a-z0-9äöüß])(m?tan|pushtan|überweisung|ueberweisung|zahlungsfreigabe|transaktion|transaction|payment|zahlung|auftrag)(?![a-z0-9äöüß])/i;

  // Only fresh codes are filled in without a click
  const AUTO_MAX_AGE_MS = 5 * 60 * 1000;

  function normalizeHost(value) {
    return String(value || '').toLowerCase().trim().replace(/^\.+|\.+$/g, '');
  }

  /**
   * Registrable domain (eTLD+1) of a host, a domain or a mail address.
   * Returns null for IP addresses, localhost and other single-label names, and for bare public suffixes.
   */
  function registrableDomain(hostOrDomain) {
    if (!hostOrDomain) return null;
    const h = normalizeHost(String(hostOrDomain).replace(/^.*@/, ''));
    if (!h || !h.includes('.') || /^[\d.]+$/.test(h) || h.includes(':') || h.includes('[')) return null;
    if (TWO_LEVEL.has(h)) return null;
    const parts = h.split('.');
    if (parts.some((p) => !p)) return null;
    if (parts.length >= 3 && TWO_LEVEL.has(parts.slice(-2).join('.'))) return parts.slice(-3).join('.');
    return parts.slice(-2).join('.');
  }

  /** Host name of a page URL ("https://a.b/x" -> "a.b"); a bare host name is passed through */
  function hostOf(pageUrl) {
    const s = String(pageUrl || '').trim();
    if (!s) return '';
    if (s.includes('://')) {
      try {
        return normalizeHost(new URL(s).hostname);
      } catch {
        return '';
      }
    }
    return normalizeHost(s);
  }

  /**
   * Is the host one of the domains or a subdomain of one? Only entries that are (or lie below) a registrable
   * domain count, so a public suffix such as "co.uk" or "github.io" in the list can never match a whole zone.
   * A host without a registrable domain (localhost, IP addresses) never matches.
   */
  function hostMatches(host, domains) {
    const h = normalizeHost(host);
    if (!h || !registrableDomain(h)) return false;
    return (domains || []).some((raw) => {
      const d = normalizeHost(raw);
      if (!d || !registrableDomain(d)) return false;
      return h === d || h.endsWith('.' + d);
    });
  }

  /** The code was issued for the page it is offered on */
  function matchesHere(code, pageUrl) {
    return !!code && hostMatches(hostOf(pageUrl), code.domains);
  }

  /** The code clearly belongs to another service than this page -> warning and masked digits instead of plain text */
  function foreignHere(code, pageUrl) {
    return !!code && (code.domains || []).length > 0 && !matchesHere(code, pageUrl);
  }

  /** "123456" -> "••••56" (the last two digits stay visible so the user can tell codes apart) */
  function maskCode(value) {
    const s = String(value || '');
    return '•'.repeat(Math.max(0, s.length - 2)) + s.slice(-2);
  }

  /**
   * Digits split into groups for reading: "482913" -> ["482", "913"], "12345678" -> ["1234", "5678"].
   * Codes of up to 4 characters stay in one group; other lengths use groups of three from the left.
   */
  function groupCode(value) {
    const s = String(value || '');
    if (s.length <= 4) return s ? [s] : [];
    const size = s.length % 3 !== 0 && s.length % 4 === 0 ? 4 : 3;
    const out = [];
    for (let i = 0; i < s.length; i += size) out.push(s.slice(i, i + size));
    return out;
  }

  /** What the suggestion bar shows for a code on this page */
  function displayCode(code, pageUrl) {
    return foreignHere(code, pageUrl) ? maskCode(code.code) : String(code.code);
  }

  /** Finance, TAN, spam or unverified codes are never used without a click, whatever else is set */
  function blockedFromAuto(code) {
    if (!code || code.autoSubmit !== true) return true; // decided by the pipeline / companion from the mail or SMS
    if (code.spam === true || code.verified === false || code.used) return true;
    return isFinance(code);
  }

  /** Is this a bank, payment or TAN code (never filled, submitted or copied without a click)? */
  function isFinance(code) {
    if (!code) return false;
    // Since 1.2 the companion flags bank/payment services and TAN/payment wording itself
    if (code.finance === true) return true;
    if (code.serviceId && FINANCE.has(String(code.serviceId).toLowerCase())) return true;
    // Codes the extension builds from mail itself still carry the subject line as `preview`
    return !!(code.preview && PAYMENT_RE.test(String(code.preview)));
  }

  /**
   * The site (registrable domain) a per-site setting is stored under, or null for pages without one
   * (localhost, IP addresses). Used for the "don't auto-submit on this site" list.
   */
  function siteOf(pageUrl) {
    return registrableDomain(hostOf(pageUrl));
  }

  /** Is the page on one of the sites listed (registrable domains, as stored by siteOf)? */
  function siteListed(pageUrl, sites) {
    const site = siteOf(pageUrl);
    if (!site || !Array.isArray(sites)) return false;
    return sites.some((s) => normalizeHost(s) === site);
  }

  /**
   * May this code be filled in on this page without a click?
   * @param {object} code      code object as delivered by the service worker
   * @param {string} pageUrl   URL or host of the top-level page
   * @param {{now?:number, maxAgeMs?:number}} [settings]
   */
  function shouldAutoFill(code, pageUrl, settings = {}) {
    if (blockedFromAuto(code)) return false;
    const now = Number.isFinite(settings.now) ? settings.now : Date.now();
    const maxAge = Number.isFinite(settings.maxAgeMs) ? settings.maxAgeMs : AUTO_MAX_AGE_MS;
    if (Number.isFinite(code.expiresAt) && code.expiresAt <= now) return false;
    if (!Number.isFinite(code.receivedAt) || now - code.receivedAt >= maxAge) return false;
    return matchesHere(code, pageUrl);
  }

  /**
   * May this code be filled in AND the form be submitted on its own?
   * Same rules as shouldAutoFill plus the user's "submit automatically" setting and the list of sites
   * the user excluded from automatic submit ("Don't auto-submit on this site").
   * @param {{autoSubmit?:boolean, noAutoSubmitSites?:string[], now?:number, maxAgeMs?:number}} [settings]
   */
  function shouldAutoSubmit(code, pageUrl, settings = {}) {
    if (settings.autoSubmit === false) return false;
    if (siteListed(pageUrl, settings.noAutoSubmitSites)) return false;
    return shouldAutoFill(code, pageUrl, settings);
  }

  const api = {
    registrableDomain,
    hostOf,
    hostMatches,
    matchesHere,
    foreignHere,
    maskCode,
    groupCode,
    displayCode,
    shouldAutoFill,
    shouldAutoSubmit,
    isFinance,
    siteOf,
    siteListed,
    FINANCE,
    PAYMENT_RE,
    AUTO_MAX_AGE_MS,
  };
  root.CAOrigin = api;
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
})(typeof self !== 'undefined' ? self : globalThis);
