'use strict';

const fs = require('node:fs');
const path = require('node:path');
const { getDomain } = require('tldts');
const i18n = require('./i18n');

/**
 * Mapping service -> login domains. Used for two things:
 *  - matching SMS senders ("Microsoft", "Google", ...) and mail sender domains to a service
 *  - deciding on which websites a code may be filled in and submitted automatically
 * Every entry in `domains` is a registrable domain (eTLD+1), never a subdomain.
 * Local additions: services.local.json in the companion folder (same format) is loaded as well.
 */
const SERVICES = require('./services.json');

/** Entries of services.local.json, or [] when the file is missing, unreadable or not a JSON array. */
const LIST_FIELDS = ['domains', 'mailDomains', 'smsSenders', 'keywords'];
const isStringList = (v) => Array.isArray(v) && v.every((x) => typeof x === 'string');

function isValidEntry(s) {
  if (!s || typeof s !== 'object' || Array.isArray(s)) return false;
  if (typeof s.id !== 'string' || !s.id || typeof s.name !== 'string' || !s.name) return false;
  return LIST_FIELDS.every((f) => s[f] === undefined || isStringList(s[f]));
}

function loadLocal(file = path.join(__dirname, '..', 'services.local.json')) {
  try {
    if (!fs.existsSync(file)) return [];
    const list = JSON.parse(fs.readFileSync(file, 'utf8'));
    // A single object instead of an array would otherwise crash the companion on start
    if (!Array.isArray(list)) throw new Error('expected a JSON array');
    // Entries the lookup below cannot use (no id or name, a list field that is not a list of strings) are left out
    const valid = list.filter(isValidEntry);
    if (valid.length < list.length) console.warn(i18n.t('services.localEntriesSkipped', { count: list.length - valid.length }));
    return valid;
  } catch (e) {
    console.warn(i18n.t('services.localUnreadable'), e.message);
  }
  return [];
}

// Banks and payment services: their codes often confirm transfers, so they are never submitted automatically.
const FINANCE = new Set(['paypal', 'sparkasse', 'vrbank', 'ing', 'dkb', 'comdirect', 'commerzbank', 'deutschebank', 'n26',
  'revolut', 'trade-republic', 'klarna', 'binance', 'coinbase', 'stripe']);

const ALL = [...loadLocal(), ...SERVICES].map((s) => ({
  ...s,
  noAuto: s.noAuto ?? FINANCE.has(s.id),
  domains: (s.domains || []).map((d) => d.toLowerCase()),
  mailDomains: (s.mailDomains || []).map((d) => d.toLowerCase()),
  smsSenders: (s.smsSenders || [s.name]).map((x) => x.toLowerCase()),
  keywords: (s.keywords || [s.name]).map((x) => x.toLowerCase()),
}));

// Ambiguous SMS senders (the same name for two services) are ignored instead of guessed
{
  const owners = new Map();
  for (const s of ALL) for (const x of s.smsSenders) {
    const k = x.replace(/[^a-z0-9]/g, '');
    owners.set(k, owners.has(k) && owners.get(k) !== s.id ? null : s.id);
  }
  for (const s of ALL) s.smsSenders = s.smsSenders.filter((x) => owners.get(x.replace(/[^a-z0-9]/g, '')) === s.id);
}

// Lookup tables built once instead of per message. Each keeps the first service in ALL order, as ALL.find() did.
/** listed domain or mail domain -> first service that lists it */
const DOMAIN_OWNER = new Map();
for (const s of ALL) for (const d of [...s.domains, ...s.mailDomains]) if (!DOMAIN_OWNER.has(d)) DOMAIN_OWNER.set(d, s);
/** per service, same order as ALL: its SMS sender names reduced to [a-z0-9] */
const SENDER_KEYS = ALL.map((s) => s.smsSenders.map((x) => x.replace(/[^a-z0-9]/g, '')));
/** reduced SMS sender name -> first service that has it */
const SENDER_OWNER = new Map();
ALL.forEach((s, i) => {
  for (const k of SENDER_KEYS[i]) if (!SENDER_OWNER.has(k)) SENDER_OWNER.set(k, s);
});

function registrable(hostOrDomain) {
  if (!hostOrDomain) return null;
  return getDomain(String(hostOrDomain).toLowerCase().replace(/^\.+|\.+$/g, ''), { allowPrivateDomains: true }) || null;
}

/**
 * Service for a host or domain. The most specific listed entry wins ("signin.aws.amazon.com" -> AWS, not Amazon),
 * but the search never climbs above the registrable domain, so "co.uk" or "evil.io" can never pick a service.
 */
function byDomain(domain) {
  const d = registrable(domain);
  if (!d) return null;
  const host = String(domain).toLowerCase().replace(/^\.+|\.+$/g, '');
  const labels = host.endsWith(`.${d}`) ? host.slice(0, -d.length - 1).split('.') : [];
  for (let i = 0; i <= labels.length; i++) {
    const candidate = [...labels.slice(i), d].join('.');
    const svc = DOMAIN_OWNER.get(candidate);
    if (svc) return svc;
  }
  return null;
}

function bySmsSender(sender) {
  const s = String(sender || '').trim().toLowerCase().replace(/[^a-z0-9]/g, '');
  if (!s || /^\d+$/.test(s)) return null; // numbers and short codes do not reveal the service
  return (
    SENDER_OWNER.get(s) ||
    ALL.find((svc, i) => SENDER_KEYS[i].some((n) => n.length >= 4 && (s.startsWith(n) || n.startsWith(s) && s.length >= 4))) ||
    null
  );
}

function escapeRe(s) {
  return s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

/** per service, same order as ALL: one compiled pattern per keyword, built once instead of per message */
const KEYWORD_RES = ALL.map((s) => s.keywords.map((k) => new RegExp(`(^|[^a-z0-9])${escapeRe(k)}([^a-z0-9]|$)`, 'i')));

/** Looks for a service name in the text ("G-123456 ist dein Google-Bestätigungscode"). */
function byText(text) {
  const t = String(text || '').toLowerCase();
  let best = null;
  let bestIdx = Infinity;
  for (let i = 0; i < ALL.length; i++) {
    const svc = ALL[i];
    for (const re of KEYWORD_RES[i]) {
      const m = re.exec(t);
      if (m && m.index < bestIdx) {
        best = svc;
        bestIdx = m.index;
      }
    }
  }
  return best;
}

/**
 * The mail display name is ignored on purpose: anyone can set it, so it must not pick a service.
 * @returns {{service: object|null, domains: string[]}}
 */
function resolveOrigin({ source, from, text, originDomain }) {
  // 1) An origin-bound code (WebOTP format) is the most reliable
  if (originDomain) {
    const d = registrable(originDomain);
    const svc = byDomain(d);
    return { service: svc, domains: unique([d, ...(svc ? svc.domains : [])]) };
  }

  if (source === 'sms') {
    const svc = bySmsSender(from) || byText(text);
    return { service: svc, domains: svc ? svc.domains : [] };
  }

  // Mail: sender domain
  const addr = String(from || '').toLowerCase();
  const fromHost = addr.includes('@') ? addr.split('@').pop() : addr;
  const fromDomain = registrable(fromHost);
  // Senders at free mail providers (someone@gmail.com) say nothing about the website
  if (isGenericMailer(fromDomain)) return { service: null, domains: [] };
  const svc = byDomain(fromHost);
  if (svc) return { service: svc, domains: unique([...svc.domains, fromDomain]) };
  // Unknown sender: the sender domain itself counts as the login domain (e.g. bank.de -> login.bank.de)
  // For mail the text is deliberately NOT used for domains: only the real sender domain counts.
  // (generic mailers and an unparsable sender already returned above, so fromDomain is set here)
  return { service: null, domains: [fromDomain] };
}

// Senders at bulk mail services and free mail providers say nothing about the website
const GENERIC_MAILERS = new Set([
  'gmail.com', 'googlemail.com', 'outlook.com', 'hotmail.com', 'live.com', 'yahoo.com', 'gmx.de', 'gmx.net', 'web.de',
  'icloud.com', 'sendgrid.net', 'amazonses.com', 'mailgun.org', 'mandrillapp.com', 'sparkpostmail.com', 'mailchimp.com',
  'mcsv.net', 'postmarkapp.com', 'sendinblue.com', 'brevo.com', 'mailjet.com', 'zendesk.com', 'freshdesk.com',
]);
function isGenericMailer(d) {
  return !d || GENERIC_MAILERS.has(d);
}

function unique(arr) {
  return [...new Set(arr.filter(Boolean))];
}

module.exports = { resolveOrigin, registrable, byDomain, bySmsSender, byText, loadLocal, SERVICES: ALL };
