'use strict';

// Deterministic test messages for the benchmark: real-world shaped SMS (the shared extraction fixtures) and
// long mails as html-to-text leaves them (links in brackets, prices, dates, order and phone numbers, footer).

const fs = require('node:fs');
const path = require('node:path');

/** Small seeded PRNG (mulberry32), so every run sees the same text. */
function rng(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function smsCases(root) {
  const file = path.join(root, 'test', 'fixtures', 'extract-cases.json');
  const { cases } = JSON.parse(fs.readFileSync(file, 'utf8'));
  return cases.map((c) => ({ source: 'sms', from: c.from || 'Microsoft', text: c.text }));
}

const FILLER = [
  'Vielen Dank für Ihre Bestellung Nr. {n7} vom {date}. Wir haben Ihre Zahlung über {price} erhalten.',
  'Your order {n8} has shipped. Track it here: [https://track.example.com/t/{n8}?ref=mail&utm_source=newsletter]',
  'Questions? Call our hotline +49 30 {n7} (Mon-Fri 9-18 Uhr) or reply to this mail.',
  'Neu im Shop: Winterjacken ab {price}, nur bis {date}. Artikel {n6} jetzt ansehen [https://shop.example.com/p/{n6}]',
  'Kundennummer {n8} - Rechnung {n6} über {price} ist am {date} fällig.',
  'Read our privacy policy [https://www.example.com/privacy] and terms [https://www.example.com/terms].',
  'You are receiving this mail because you signed up at example.com. Unsubscribe [https://mail.example.com/u/{n8}]',
  'Ticket #{n6}: Our support team will get back to you within 24 h. Reference {n7}.',
  'IBAN DE89 3704 0044 0532 0130 00, amount {price}, due {date}.',
  'Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore.',
  'SAVE20 - use this voucher at checkout. Valid until {date} for orders over {price}.',
  '© 2026 Example GmbH, Musterstraße 1, 10115 Berlin. Registergericht Berlin HRB {n6}.',
  'Forgot your password? Reset it here [https://www.example.com/reset?id={n8}] - the link is valid for 24 h.',
  'Use promo code WINTER{n2} at checkout and save 10 %. Verify your new address in your account settings.',
];

function fill(line, rand) {
  const digits = (k) => String(Math.floor(rand() * 10 ** k)).padStart(k, '1');
  return line
    .replace(/\{n(\d)\}/g, (m, k) => digits(Number(k)))
    .replace(/\{date\}/g, () => `${1 + Math.floor(rand() * 28)}.${1 + Math.floor(rand() * 12)}.2026`)
    .replace(/\{price\}/g, () => `${Math.floor(rand() * 500)},${digits(2)} €`);
}

/**
 * A mail body of about `size` characters. `code`: where the verification sentence goes ('top', 'bottom' or 'none').
 */
function longMail(size, code, seed = 1) {
  const rand = rng(seed);
  const lines = [];
  let len = 0;
  while (len < size) {
    const line = fill(FILLER[Math.floor(rand() * FILLER.length)], rand);
    lines.push(line);
    len += line.length + 1;
  }
  const sentence = 'Your verification code is: 482913. It expires in 10 minutes.';
  if (code === 'top') lines.splice(2, 0, sentence);
  if (code === 'bottom') lines.splice(lines.length - 2, 0, sentence);
  return lines.join('\n');
}

const AUTH = [
  'mx.google.com; dkim=pass header.i=@accounts.example.com header.s=s1 header.b=abc; ' +
    'spf=pass (google.com: domain of noreply@accounts.example.com designates 1.2.3.4 as permitted sender) ' +
    'smtp.mailfrom=noreply@accounts.example.com; dmarc=pass (p=REJECT sp=REJECT dis=NONE) header.from=example.com',
];

function mails(size) {
  return ['top', 'bottom', 'none'].map((where, i) => ({
    name: `mail ${Math.round(size / 1024)} KB, code ${where}`,
    msg: {
      source: 'gmail',
      from: 'noreply@accounts.example.com',
      subject: where === 'none' ? 'Your weekly digest' : 'Your sign-in code',
      text: longMail(size, where, 7 + i),
      authResults: AUTH,
    },
  }));
}

/** Worst case: one long line full of numbers and keywords, as a table or a CSV export mangled into one line. */
function oneLineTable(size) {
  let t = 'Your code: 482913\n';
  for (let i = 0; t.length < size; i++) t += `Tabelle ${1000 + (i % 9000)} Wert ${(i * 7919) % 100000} code AB${i % 999}X `;
  return { name: `one-line table ${Math.round(size / 1024)} KB`, msg: { source: 'gmail', from: 'reports@example.com', subject: 'Report', text: t, authResults: AUTH } };
}

module.exports = { smsCases, longMail, mails, oneLineTable, rng };
