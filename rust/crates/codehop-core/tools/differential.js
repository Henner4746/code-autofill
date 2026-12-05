'use strict';

// Differential test: runs the JavaScript originals (companion/src of Codehop 1.x, removed in 2.0) and codehop-core
// (examples/differential.rs) on the same generated inputs and reports every difference.
//
//   git worktree add ../codehop-1.x "$(git log -1 --format=%H --diff-filter=D -- companion/package.json)^"
//   npm ci --prefix ../codehop-1.x/companion
//   cargo build --release --example differential -p codehop-core
//   CODEHOP_JS_COMPANION=../codehop-1.x/companion node rust/crates/codehop-core/tools/differential.js \
//     <path to differential(.exe)> [count] [seed]
//
// CODEHOP_JS_COMPANION is the companion/ folder of a 1.x checkout with its node_modules. Exits with 1 when any
// result differs.

const path = require('node:path');
const { spawnSync } = require('node:child_process');

if (!process.env.CODEHOP_JS_COMPANION) {
  console.error('CODEHOP_JS_COMPANION must name the companion/ folder of a Codehop 1.x checkout (see the header)');
  process.exit(2);
}
const SRC = path.join(path.resolve(process.env.CODEHOP_JS_COMPANION), 'src');
const { extractCode, normalize } = require(path.join(SRC, 'extract'));
const services = require(path.join(SRC, 'services'));
const { parseAuthResults } = require(path.join(SRC, 'mailauth'));
const pairing = require(path.join(SRC, 'pairing'));
const { ingest } = require(path.join(SRC, 'ingest'));
const { CodeStore } = require(path.join(SRC, 'store'));

const [bin, countArg, seedArg] = process.argv.slice(2);
if (!bin) {
  console.error('usage: node differential.js <differential binary> [count] [seed]');
  process.exit(2);
}
const COUNT = Number(countArg) || 100000;
let seed = Number(seedArg) || 20261204;

// mulberry32
function rnd() {
  seed |= 0;
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
}
const int = (a, b) => a + Math.floor(rnd() * (b - a + 1));
const pick = (list) => list[Math.floor(rnd() * list.length)];
const chance = (p) => rnd() < p;
const digits = (n) => Array.from({ length: n }, () => String(int(0, 9))).join('');
const upper = (n, set = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789') => Array.from({ length: n }, () => pick(set)).join('');

// ---------------------------------------------------------------------------------------------- extract

const KEYWORDS = ['code', 'Code', 'CODE', 'Bestätigungscode', 'BESTÄTIGUNGSCODE', 'bestaetigungscode', 'Sicherheitscode',
  'verification', 'Verify', 'security  code', 'Security\tCode', 'sign-in code', 'sign in\ncode', 'login code', 'one-time',
  'One Time', 'TAN', 'mTAN', 'smsTAN', 'PIN', 'OTP', 'passcode', 'Passwort', 'password', '2FA', 'two-factor', 'kód', 'KÓD',
  'κωδικός', 'ΚΩΔΙΚΌΣ', 'ΚΩΔΙΚΟΣ', 'код', 'КОД', 'codice', 'cod', 'koodi', 'kode', 'pincode', 'Kennwort', 'prüfcode',
  'PRÜFCODE', 'Einmalcode', 'Anmeldecode', 'barcode', 'Postleitzahlcode', 'verificatiecode', 'código', 'Auth code',
  'confirmation code', 'access code', 'authentication', 'bestätigungsnummer'];
const NEGATIVE = ['Bestellnummer', 'order', 'Order #', 'Rechnung', 'invoice', 'Kunden-Nr.', 'customer', 'tracking',
  'Sendung', 'Konto', 'account no', 'Account   Nr', 'account number', 'accountnumber', 'IBAN', 'Betrag', 'amount',
  'Summe', 'total', 'Tel.', 'tel', 'phone', 'Telefon', 'hotline', 'PLZ', 'Postleitzahl', 'ticket', 'Referenz',
  'reference', 'Ref.', 'Artikel', 'item'];
const SEPARATORS = [' ', ' ', ' ', '  ', '\t', '\n', '\n', '\r\n', '\r', ' ', '-', '.', ',', ':', '/', '+', '#',
  '€', '$', '%', '(', ')', '​', '‌', '﻿', ' ', '　', ' ', '_', '©', '!', '?', ';', '"', "'",
  '@', '|', '', '', ''];
const UNITS = ['EUR', 'eur', 'Eur', 'USD', 'usd', 'Uhr', 'uhr', 'h', 'H', 'min', 'MIN', 'hours', 'minutes', '€', '$', '%',
  'Uhrzeit', 'hx', 'h_'];
const WORDS = ['Hallo', 'Ihr', 'ist', 'dein', 'your', 'is', 'the', 'Google', 'Microsoft', 'PayPal', 'Danke', 'copyright',
  'Copyright', 'COPYRIGHT', 'Jan', 'jan.', 'März', 'Mär', 'MÄR', 'May', 'Okt', 'dec', 'Dezember', 'am', 'um', 'Gleis',
  'Instagram', 'Bestandskunde', '😀', 'x', 'é', 'ß', 'İ', 'ſ', 'K', 'Überweisung', 'G', 'AB', 'ABC', 'ABCD', 'a',
  'Zahlung', 'lorem ipsum dolor sit amet', 'Verwende', 'lautet', 'expires', 'Valid for 10 minutes.'];

function number() {
  switch (int(0, 12)) {
    case 0: return pick(['2025', '2026', '2027', '1999', '2000', '2100', '1900', '2024', '2028']);
    case 1: return pick(['12.05.', '1.2.2026', '12. 5.', '3.4.', '31.12.2026', '1.12. ']);
    case 2: return upper(int(3, 12));
    case 3: return upper(int(1, 4), 'ABCDEFGHIJKLMNOPQRSTUVWXYZ') + '-' + digits(int(3, 9));
    case 4: return digits(int(2, 5)) + pick([' ', '-', ' ', '  ']) + digits(int(2, 5));
    case 5: return pick(['+49 30 1234567', '+1 (415) 555-0132', '+4915112345678', '+ 49 123', '+49', '(+49) 1234']);
    case 6: return digits(1).repeat(int(4, 8));
    case 7: return digits(int(4, 8)) + pick(UNITS);
    case 8: return digits(int(1, 3)) + pick(['.', ',', ':', '/', '-']) + digits(int(1, 8));
    default: return digits(int(1, 10));
  }
}

function webotpLine() {
  const host = pick(['example.com', 'login.example.co.uk', 'Example.COM', 'a.b', 'x.c0m', 'bad', '-a.io', 'sub.domain.de',
    'example.c', '.com', 'a..b.com']);
  const code = pick([digits(int(2, 13)), upper(int(3, 12)), 'AB-12', '12-34-56', digits(6) + 'x']);
  let line = `@${host}${pick([' ', '  ', '\t', ''])}#${code}`;
  if (chance(0.3)) line += `${pick([' ', '  ', ''])}@${pick(['other.example.org', 'x.y', 'bad', 'iframe.example.com'])}`;
  if (chance(0.2)) line += pick([' ', '\t', ' x', '!']);
  return line;
}

function extractText() {
  const parts = [];
  const n = chance(0.05) ? int(60, 300) : int(1, 30);
  for (let i = 0; i < n; i++) {
    const r = rnd();
    if (r < 0.22) parts.push(pick(KEYWORDS));
    else if (r < 0.3) parts.push(pick(NEGATIVE));
    else if (r < 0.6) parts.push(number());
    else parts.push(pick(WORDS));
    parts.push(pick(SEPARATORS));
  }
  let text = parts.join('');
  if (chance(0.15)) text += pick(['\n', '\n\n', '\r\n', ' ']) + webotpLine();
  if (chance(0.05)) text = pick(['  ', '\n', '​', '\t']) + text + pick(['  ', '\n ', '﻿']);
  return text;
}

// ---------------------------------------------------------------------------------------------- domains

const LABELS = ['example', 'co', 'uk', 'com', 'github', 'io', 'paypal', 'evil', 'login', 'www', 'xn--pypal-4ve', 'localhost',
  '1', '127', '0', '255', '0x7f', '0x', '192', '168', 'a-b', '-a', 'b-', '_dmarc', 'ck', 'kawasaki', 'city', 'jp', 'blogspot',
  'appspot', 's3', 'amazonaws', 'compute', 'bücher', 'ÄÖÜ', 'test', 'local', 'x', 'de', 'au', 'gov', 'withgoogle',
  'pages', 'dev', 'web', 'app', 'herokuapp', 'cloudfront', 'net', 'ts', '', 'a'.repeat(64), 'zz', 'Ab', 'MAIL', 'é', 'f00'];

function host() {
  let h = Array.from({ length: int(1, 5) }, () => pick(LABELS)).join('.');
  if (chance(0.1)) h = pick(['user@', '@', 'a@b@', ' ', 'https://', 'http://u:p@', '//', 'ftp://', 'mailto:']) + h;
  if (chance(0.1)) h += pick([':443', ':', ':x', '/path', '?q=1', '#f', ' ', '.', '..', ':8080/x']);
  if (chance(0.05)) h = '.' + h;
  if (chance(0.05)) h = h.toUpperCase();
  return h;
}

/** Every rule of data/psl-trie.txt as a host, with zero to two labels in front ("*" becomes a label too). */
function pslHosts() {
  const lines = require('node:fs')
    .readFileSync(path.join(__dirname, '..', 'data', 'psl-trie.txt'), 'utf8')
    .split(/\r?\n/)
    .filter((l) => l && !l.startsWith('//'));
  const out = [];
  for (const line of lines) {
    const stack = []; // ancestors, nearest first
    let label = '';
    const flush = () => {
      if (label) out.push([label.replace(/\+$/, ''), ...stack].join('.'));
    };
    for (const ch of line) {
      if (ch === '(') {
        flush();
        stack.unshift(label.replace(/\+$/, ''));
        label = '';
      } else if (ch === ')') {
        flush();
        label = '';
        stack.shift();
      } else if (ch === ',') {
        flush();
        label = '';
      } else label += ch;
    }
    flush();
  }
  return out.flatMap((r) => {
    const h = r.replace(/\*/g, 'x');
    return [h, `a.${h}`, `b.a.${h}`, `www.${h}`];
  });
}

// ---------------------------------------------------------------------------------------------- headers

const AUTH = ['mx.google.com', ';', '; ', 'dkim=pass', 'dmarc=pass', 'DMARC=PASS', 'dmarc=bestguesspass', 'spf=fail',
  'compauth=pass', 'dkim/1=pass', 'dkim/x=pass', 'header.from=example.com', 'header.d=x.com', 'header.i=@a.b.com',
  'header.from="Ex\\"ample.COM"', 'smtp.mailfrom=a@b.com', '(comment dmarc=pass header.from=evil.com)', '((nested) x)',
  '(unbalanced', ')', '"quoted ; value"', '\\"', '"', '\\', '\\(', '=', ' ', '  ', '\t', '\r\n ', 'reason=100', 'x',
  'policy.dmarc=none', 'header.b=abc/def+', 'p=REJECT', 'action=none', 'a = b', 'a= "b c"', 'é=ü', 'k=v;k=w', '"a\\\nb"'];

function authHeader() {
  return Array.from({ length: int(1, 14) }, () => pick(AUTH)).join(pick(['', ' ', ' ', '; ']));
}

// ---------------------------------------------------------------------------------------------- payment, senders

const PAY = ['TAN', 'tan', 'mTAN', 'MTAN', 'pushTAN', 'Überweisung', 'ÜBERWEISUNG', 'überweisung', 'ueberweisung',
  'Zahlungsfreigabe', 'Transaktion', 'transaction', 'Payment', 'zahlung', 'Auftrag', 'puſhtan', 'tranſaction',
  'Klarna', 'Instagram', 'Bestandskunde', 'Auftrags', 'Tanne', 'Titan', 'stand'];
const AROUND = ['', ' ', 'x', '1', 'ä', 'Ü', '_', '-', '.', '😀', 'é', '́', 'ß', '²', 'ⓐ', '\n'];

function paymentText() {
  return Array.from({ length: int(1, 6) }, () => pick(AROUND) + pick(PAY) + pick(AROUND)).join(pick(['', ' ']));
}

const SENDER_WORDS = services.SERVICES.flatMap((s) => [...s.smsSenders, s.name, ...s.keywords]);
function senderText() {
  return Array.from({ length: int(1, 3) }, () => {
    let w = pick(SENDER_WORDS);
    if (chance(0.3)) w = w.toUpperCase();
    if (chance(0.2)) w = w.slice(0, int(1, w.length));
    return pick(['', ' ', '-', '+49', '1']) + w + pick(['', ' ', '.', 'x', '123']);
  }).join(pick([' ', '', '-', '\n']));
}

const URLS = ['http://', 'https://', 'HTTP://', 'ftp://', '', 'http:/', 'http://u@'];
const PHOSTS = ['localhost', '127.0.0.1', '192.168.1.2', '10.0.0.1', '172.16.0.1', '172.32.0.1', '100.64.0.1', '8.8.8.8',
  'my-pc.local', 'pc.ts.net', 'ts.net', 'local', 'evil.com', '[::1]', '0177.0.0.1', '192.168.1', 'MY-PC.LOCAL.', '-pc.local'];

function pairingUrl() {
  let u = pick(URLS) + pick(PHOSTS);
  if (chance(0.5)) u += pick([':47823', ':', ':0', ':65535', ':65536', ':1x', '::1']);
  if (chance(0.3)) u += pick(['/', '/api', '/?x', '#f', '/a b', '/%20', '\\x', '@evil.com']);
  if (chance(0.1)) u = pick([' ', '\t', '']) + u + pick([' ', '\n', '']);
  return u;
}

// ---------------------------------------------------------------------------------------------- run

const paymentRe = /(?<![\p{L}\p{N}])(m?tan|pushtan|überweisung|ueberweisung|zahlungsfreigabe|transaktion|transaction|payment|zahlung|auftrag)(?![\p{L}\p{N}])/iu;
const id = (s) => (s ? s.id : null);

/** JSON with sorted object keys, so key order does not count as a difference. */
function canonical(v) {
  if (Array.isArray(v)) return `[${v.map(canonical).join(',')}]`;
  if (v && typeof v === 'object') {
    return `{${Object.keys(v).filter((k) => v[k] !== undefined).sort().map((k) => `${JSON.stringify(k)}:${canonical(v[k])}`).join(',')}}`;
  }
  return JSON.stringify(v === undefined ? null : v);
}

const YEAR = new Date().getFullYear();
const NOW = Date.now();
const MAIL_DOMAINS = services.SERVICES.flatMap((s) => [...s.domains, ...s.mailDomains]).concat(['gmail.com', 'web.de']);
const MODES = [
  { mode: 'extract', args: [String(YEAR)], count: COUNT, gen: extractText, js: (t) => extractCode(t) },
  { mode: 'normalize', count: Math.ceil(COUNT / 10), gen: extractText, js: (t) => normalize(t) },
  { mode: 'registrable', count: Math.ceil(COUNT / 5), gen: host, js: (h) => services.registrable(h) },
  { mode: 'registrable', label: 'registrable (every PSL rule)', inputs: pslHosts(), js: (h) => services.registrable(h) },
  { mode: 'auth', count: Math.ceil(COUNT / 5), gen: authHeader, js: (h) => parseAuthResults(h) },
  { mode: 'payment', count: Math.ceil(COUNT / 5), gen: paymentText, js: (t) => paymentRe.test(t) },
  { mode: 'sms_sender', count: Math.ceil(COUNT / 10), gen: senderText, js: (t) => id(services.bySmsSender(t)) },
  { mode: 'by_text', count: Math.ceil(COUNT / 10), gen: senderText, js: (t) => id(services.byText(t)) },
  {
    mode: 'origin',
    count: Math.ceil(COUNT / 10),
    gen: () => ({
      source: pick(['sms', 'gmail', 'outlook']),
      from: chance(0.5) ? senderText() : `${pick(['noreply', 'a.b', ''])}@${host()}`,
      text: senderText(),
      originDomain: chance(0.2) ? host() : undefined,
    }),
    js: (o) => {
      const r = services.resolveOrigin(o);
      return { service: id(r.service), domains: r.domains };
    },
  },
  { mode: 'pairing_url', count: Math.ceil(COUNT / 10), gen: pairingUrl, js: (u) => pairing.isPairingUrl(u) },
  {
    mode: 'ingest',
    args: [String(NOW)],
    count: Math.ceil(COUNT / 5),
    gen: () => {
      const source = pick(['sms', 'gmail', 'outlook']);
      const domain = host();
      const from = source === 'sms' ? senderText() : `${pick(['noreply', 'service', 'x'])}@${chance(0.5) ? pick(MAIL_DOMAINS) : domain}`;
      const fd = from.split('@').pop();
      const auth = chance(0.3)
        ? []
        : Array.from({ length: int(1, 2) }, () =>
            chance(0.6) ? `mx.google.com; ${pick(['dmarc', 'dkim', 'spf'])}=${pick(['pass', 'fail', 'bestguesspass'])} ${pick(['header.from', 'header.d', 'header.i'])}=${pick([fd, `@${fd}`, 'evil.example', domain])}${chance(0.2) ? '; compauth=pass' : ''}` : authHeader(),
          );
      return {
        source,
        id: String(int(1, 1e6)),
        from,
        fromName: chance(0.3) ? pick(['GitHub', 'Bank', '']) : '',
        subject: chance(0.5) ? pick(['Ihr Code', 'Your code', 'Überweisung', 'Payment', '']) : '',
        text: chance(0.8) ? extractText() : paymentText() + ' ' + number(),
        receivedAt: NOW - int(0, 300000),
        authResults: auth,
        spam: chance(0.2),
      };
    },
    js: (msg) => {
      const item = ingest(new CodeStore({ now: () => NOW }), { ...msg }, { info() {} });
      if (!item) return null;
      const { code, from, domains, autoSubmit, finance, serviceId } = item;
      return { code, from, domains, autoSubmit, finance, serviceId };
    },
  },
];

let failed = 0;
for (const m of MODES) {
  const inputs = m.inputs || Array.from({ length: m.count }, m.gen);
  const lines = inputs.map((x) => JSON.stringify(x)).join('\n') + '\n';
  const r = spawnSync(bin, [m.mode, ...(m.args || [])], { input: lines, maxBuffer: 1 << 30 });
  if (r.status !== 0) {
    console.error(`${m.mode}: binary failed: ${r.stderr}`);
    process.exit(2);
  }
  const outputs = r.stdout.toString('utf8').trimEnd().split('\n');
  let diffs = 0;
  let found = 0;
  let auto = 0;
  for (let i = 0; i < inputs.length; i++) {
    const want = canonical(m.js(inputs[i]));
    if (!['null', 'false', '[]', '""'].includes(want)) found++;
    if (want.includes('"autoSubmit":true')) auto++;
    const got = canonical(JSON.parse(outputs[i]));
    if (want !== got) {
      if (diffs < 5) console.log(`${m.label || m.mode} differs for ${JSON.stringify(inputs[i])}\n  js:   ${want}\n  rust: ${got}`);
      diffs++;
    }
  }
  console.log(`${m.label || m.mode}: ${inputs.length} inputs (${found} with a result${auto ? `, ${auto} auto-submitted` : ''}), ${diffs} differences`);
  failed += diffs;
}
process.exit(failed ? 1 : 0);
