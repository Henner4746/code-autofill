// GENERIERT aus companion/src/extract.js – nicht von Hand ändern, sondern: node scripts/sync-shared.js
(function (root) {
  const module = { exports: {} };
'use strict';

/**
 * Findet Einmal-Codes (OTP / 2FA / Bestätigungscodes) in SMS- oder Mail-Text.
 *
 * Reihenfolge:
 *  1. Standardformat für ursprungsgebundene Codes (WebOTP): letzte Zeile "@example.com #123456"
 *  2. Schlüsselwort-Heuristik: Kandidaten in der Nähe von Wörtern wie "Code", "Bestätigungscode", "verification" ...
 *  3. Fallback: genau ein eindeutiger 4–8-stelliger Zahlenblock in einer kurzen Nachricht
 */

const KEYWORDS = [
  // Deutsch
  'code', 'bestätigungscode', 'bestaetigungscode', 'sicherheitscode', 'verifizierungscode', 'verifikationscode',
  'einmalcode', 'einmalkennwort', 'einmalpasswort', 'anmeldecode', 'zugangscode', 'freigabecode', 'aktivierungscode',
  'prüfcode', 'pruefcode', 'kennwort', 'tan', 'mtan', 'smstan', 'pin', 'otp', 'passcode', 'bestätigungsnummer',
  // Englisch
  'verification', 'verify', 'security code', 'login code', 'sign-in code', 'sign in code', 'one-time', 'one time',
  'authentication', 'auth code', 'confirmation code', 'access code', 'passcode', 'password', '2fa', 'two-factor',
  // weitere Sprachen
  'código', 'codigo', 'kod', 'kód', 'codice', 'cod', 'koodi', 'kode', 'κωδικός', 'код', 'pincode', 'verificatiecode',
];

const KEYWORD_RE = new RegExp(
  '(' + KEYWORDS.map((k) => k.replace(/[.*+?^${}()|[\]\\-]/g, '\\$&').replace(/ /g, '\\s+')).join('|') + ')',
  'gi'
);

// Wörter, die eher auf Bestell-/Rechnungs-/Kundennummern hinweisen – Kandidaten dort abwerten.
const NEGATIVE_CONTEXT = /(bestell|order|rechnung|invoice|kunden|customer|tracking|sendung|konto|account\s*(no|nr|number)|iban|betrag|amount|summe|total|tel\.?|phone|telefon|hotline|plz|postleitzahl|ticket|referenz|reference|ref\.?|artikel|item)/i;

const WEBOTP_RE = /^@([a-z0-9.-]+\.[a-z]{2,})\s+#([A-Za-z0-9-]{3,12})(?:\s+@([a-z0-9.-]+\.[a-z]{2,}))?\s*$/i;

/** Kandidaten-Muster. */
const CANDIDATE_RES = [
  // Präfix-Codes wie "G-123456" (Google) – nur der Zahlenteil wird eingegeben
  { re: /\b[A-Z]{1,3}-(\d{4,8})\b/g, kind: 'prefixed' },
  // Zahlen mit Leerzeichen oder Bindestrich in der Mitte, z. B. "123 456" oder "123-456"
  { re: /(?<!\d[.,:/-]|[\d+])(\d{3,4})[  -](\d{3,4})(?!\d|[.,:/-]\d|\s?(?:€|eur|usd|\$|%))/gi, kind: 'split' },
  // Reine Zahl 4–8 Stellen
  { re: /(?<!\d[.,:/-]|[\d+#€$])(\d{4,8})(?!\d|[.,:/-]\d|\s?(?:€|eur|usd|\$|%|uhr\b|h\b|min\b))/gi, kind: 'digits' },
  // Alphanumerisch (mind. eine Ziffer und ein Buchstabe), 5–10 Zeichen, nur Großbuchstaben
  { re: /\b(?=[A-Z0-9]*\d)(?=[A-Z0-9]*[A-Z])([A-Z0-9]{5,10})\b/g, kind: 'alnum' },
];

function normalize(text) {
  return String(text || '')
    .replace(/\r\n?/g, '\n')
    .replace(/[\u200b-\u200d\ufeff]/g, '')
    // Only runs of two or more and single tabs: replacing every single space by itself was the costly part
    .replace(/[ \t]{2,}|\t/g, ' ')
    .trim();
}

function looksLikeYear(code, text, index) {
  if (!/^(19|20)\d{2}$/.test(code)) return false;
  const around = text.slice(Math.max(0, index - 12), index + code.length + 12);
  if (/[©]|copyright|\d{1,2}\.\s?\d{1,2}\.|\b(jan|feb|mär|mar|apr|mai|may|jun|jul|aug|sep|okt|oct|nov|dez|dec)/i.test(around)) return true;
  const y = Number(code);
  const now = new Date().getFullYear();
  return Math.abs(y - now) <= 1; // aktuelles Jahr (z. B. im Footer) ist fast nie ein Code
}

function keywordPositions(text) {
  const out = [];
  KEYWORD_RE.lastIndex = 0;
  let m;
  while ((m = KEYWORD_RE.exec(text))) {
    // "code" innerhalb anderer Wörter (z. B. "Postleitzahlcode" ok, "barcode" egal) – Wortgrenze links prüfen
    out.push({ index: m.index, end: m.index + m[0].length, word: m[0].toLowerCase() });
  }
  return out;
}

const PRIO = { prefixed: 4, split: 3, digits: 2, alnum: 1 };

function collectCandidates(text) {
  const cands = [];
  for (const { re, kind } of CANDIDATE_RES) {
    re.lastIndex = 0;
    let m;
    while ((m = re.exec(text))) {
      let code;
      if (kind === 'split') code = m[1] + m[2];
      else code = m[1];
      if (kind === 'split' && code.length > 8) continue;
      const index = m.index;
      cands.push({ code, kind, index, end: index + m[0].length });
    }
  }
  // Überlappende Kandidaten: spezifischere Art bevorzugen (prefixed > split > digits > alnum)
  cands.sort((a, b) => a.index - b.index || PRIO[b.kind] - PRIO[a.kind]);
  const result = [];
  for (const c of cands) {
    // result stays sorted and free of overlaps and no kept candidate starts after c, so only the last one can
    // overlap c: one comparison instead of a search through all of them (linear instead of quadratic)
    const last = result[result.length - 1];
    if (last && c.index < last.end) {
      if (PRIO[c.kind] > PRIO[last.kind]) result[result.length - 1] = c;
      continue;
    }
    result.push(c);
  }
  return result;
}

/**
 * True when only whitespace (as String.prototype.trim sees it) stands between the candidate and the line breaks
 * around it, i.e. the trimmed line is the candidate itself. Stops at the first other character, so a long line
 * costs nothing (cutting out and trimming the whole line per candidate made long one-line mails quadratic).
 */
function aloneOnLine(text, start, end) {
  for (let i = start - 1; i >= 0 && text[i] !== '\n'; i--) if (!/\s/.test(text[i])) return false;
  for (let i = end; i < text.length && text[i] !== '\n'; i++) if (!/\s/.test(text[i])) return false;
  return true;
}

function scoreCandidate(c, text, keywords) {
  let score = 0;
  const { code } = c;

  // Länge: 6 ist am häufigsten
  if (code.length === 6) score += 3;
  else if (code.length === 4 || code.length === 5 || code.length === 7 || code.length === 8) score += 1.5;
  else score += 0.5;

  if (c.kind === 'prefixed') score += 3;
  if (c.kind === 'alnum') score -= 1.5; // Alphanumerisch nur mit starkem Kontext
  if (c.kind === 'digits' && looksLikeYear(code, text, c.index)) score -= 3;
  if (/^(\d)\1+$/.test(code)) score -= 2; // 000000 / 111111

  // Steht der Code alleine in einer Zeile?
  if (aloneOnLine(text, c.index, c.end)) score += 3;

  // Nähe zu Schlüsselwörtern. keywords are sorted and never overlap, so only two can be nearest: the last one
  // ending at or before the candidate and the one after it (binary search instead of a scan of all of them)
  let lo = 0;
  let hi = keywords.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (keywords[mid].end <= c.index) lo = mid + 1;
    else hi = mid;
  }
  let best = Infinity;
  if (lo > 0) best = c.index - keywords[lo - 1].end; // Schlüsselwort davor (typisch: "Code: 123456")
  if (lo < keywords.length) {
    const k = keywords[lo];
    // dahinter ("123456 ist dein Code"), sonst überlappt es den Kandidaten
    const dist = c.end <= k.index ? (k.index - c.end) * 1.5 : 0;
    if (dist < best) best = dist;
  }
  if (best <= 5) score += 6;
  else if (best <= 25) score += 4.5;
  else if (best <= 80) score += 3;
  else if (best <= 200) score += 1;
  else if (keywords.length) score -= 1;

  // Negativer Kontext direkt davor
  const before = text.slice(Math.max(0, c.index - 30), c.index);
  if (NEGATIVE_CONTEXT.test(before)) score -= 5;
  // Telefonnummer-artig (+49 …) oder Uhrzeit
  // International numbers with several groups ("+49 30 1234567", "+1 (415) 555-0132") count as phone numbers too
  if (/[+]\s?\d*\s*$/.test(before) || /[+]\d[\d\s()./-]*$/.test(before)) score -= 5;

  return score;
}

/**
 * @param {string} text  Nachrichtentext (bei Mails: Betreff + "\n" + Text)
 * @returns {{code:string, confidence:number, originDomain?:string, kind:string}|null}
 */
function extractCode(text) {
  const t = normalize(text);
  if (!t) return null;

  // 1) WebOTP-Format in der letzten Zeile
  // t is trimmed, so its last line is never blank: no need to split the whole text into lines
  const last = t.slice(t.lastIndexOf('\n') + 1).trim();
  const web = WEBOTP_RE.exec(last);
  if (web) {
    return { code: web[2], confidence: 1, originDomain: web[1].toLowerCase(), kind: 'webotp' };
  }

  const keywords = keywordPositions(t);
  const cands = collectCandidates(t);
  if (!cands.length) return null;

  const scored = cands
    .map((c) => ({ ...c, score: scoreCandidate(c, t, keywords) }))
    .sort((a, b) => b.score - a.score);

  const top = scored[0];
  const second = scored[1];

  // Ohne Schlüsselwort nur akzeptieren, wenn die Nachricht kurz und der Kandidat eindeutig ist
  if (!keywords.length) {
    const numeric = scored.filter((s) => s.kind !== 'alnum');
    if (t.length <= 220 && numeric.length === 1 && numeric[0].score >= 3) {
      return { code: numeric[0].code, confidence: 0.5, kind: numeric[0].kind };
    }
    return null;
  }

  if (top.score < 5) return null;
  if (top.kind === 'alnum' && top.score < 6) return null;

  let confidence = Math.min(1, top.score / 12);
  if (second && second.score >= top.score - 1 && second.code !== top.code) confidence *= 0.6;
  return { code: top.code, confidence: Math.round(confidence * 100) / 100, kind: top.kind };
}

module.exports = { extractCode, normalize, KEYWORDS };
  root.CAExtract = module.exports;
})(typeof self !== 'undefined' ? self : globalThis);
if (typeof module !== 'undefined' && module.exports) module.exports = (typeof self !== 'undefined' ? self : globalThis).CAExtract;
