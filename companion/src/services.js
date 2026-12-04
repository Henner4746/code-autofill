'use strict';

const { getDomain } = require('tldts');

/**
 * Zuordnung Dienst -> Login-Domains. Wird für zwei Dinge genutzt:
 *  - SMS-Absender ("Microsoft", "Google", ...) und Mail-Absenderdomains einem Dienst zuordnen
 *  - entscheiden, auf welchen Webseiten ein Code automatisch eingefügt + abgeschickt werden darf
 * Alle Einträge in `domains` sind registrierbare Domains (eTLD+1), keine Subdomains.
 * Eigene Ergänzungen: services.local.json im Companion-Ordner (gleiches Format), wird zusätzlich geladen.
 */
const SERVICES = require('./services.json');

function loadLocal() {
  try {
    const path = require('node:path');
    const fs = require('node:fs');
    const p = path.join(__dirname, '..', 'services.local.json');
    if (fs.existsSync(p)) return JSON.parse(fs.readFileSync(p, 'utf8'));
  } catch (e) {
    console.warn('[services] services.local.json konnte nicht gelesen werden:', e.message);
  }
  return [];
}

// Banken/Zahlungsdienste: Codes dort bestätigen oft Überweisungen – nie automatisch absenden.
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

// Mehrdeutige SMS-Absender (gleicher Name bei zwei Diensten) werden ignoriert statt zu raten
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
  if (!s || /^\d+$/.test(s)) return null; // Nummern/Kurzwahlen verraten den Dienst nicht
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

/** Sucht den Dienstnamen im Text ("G-123456 ist dein Google-Bestätigungscode"). */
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
  // 1) Ursprungsgebundener Code (WebOTP-Format) ist am verlässlichsten
  if (originDomain) {
    const d = registrable(originDomain);
    const svc = byDomain(d);
    return { service: svc, domains: unique([d, ...(svc ? svc.domains : [])]) };
  }

  if (source === 'sms') {
    const svc = bySmsSender(from) || byText(text);
    return { service: svc, domains: svc ? svc.domains : [] };
  }

  // Mail: Absenderdomain
  const addr = String(from || '').toLowerCase();
  const fromHost = addr.includes('@') ? addr.split('@').pop() : addr;
  const fromDomain = registrable(fromHost);
  // Absender von Freemailern (privat@gmail.com) sagen nichts über die Webseite aus
  if (isGenericMailer(fromDomain)) return { service: null, domains: [] };
  const svc = byDomain(fromHost);
  if (svc) return { service: svc, domains: unique([...svc.domains, fromDomain]) };
  // Unbekannter Absender: die Absenderdomain selbst gilt als Login-Domain (z. B. bank.de -> login.bank.de)
  // Der Text wird bei Mails bewusst NICHT für Domains genutzt: Nur die echte Absenderdomain zählt.
  const generic = isGenericMailer(fromDomain) ? null : fromDomain;
  return { service: null, domains: generic ? [generic] : [] };
}

// Absender von Massenmail-Diensten/Freemailern sagen nichts über die Webseite aus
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

module.exports = { resolveOrigin, registrable, byDomain, bySmsSender, byText, SERVICES: ALL };
