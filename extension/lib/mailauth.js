// GENERATED from companion/src/mailauth.js - do not edit by hand, run: node scripts/sync-shared.js
(function (root, nodeRequire) {
  const module = { exports: {} };
  const origin = () => {
    const o = root.CAOrigin || (nodeRequire ? nodeRequire('./origin.js') : null);
    if (!o || typeof o.registrableDomain !== 'function') throw new Error('lib/origin.js not loaded');
    return o;
  };
  const require = (name) => {
    if (name === './services') return { registrable: (h) => origin().registrableDomain(h) };
    throw new Error(`mailauth.js: unexpected require(${name})`);
  };
'use strict';

const { registrable } = require('./services');

/**
 * Splits one Authentication-Results header (RFC 8601) into its results.
 * Comments in parentheses are dropped and every result is read token by token, so text a sender controls
 * (the local part in smtp.mailfrom, the domain named in an SPF comment) can never pose as "dmarc=pass".
 * @param {string} header
 * @returns {{method:string, result:string, props:Record<string,string>}[]}
 */
function parseAuthResults(header) {
  // 1) Drop comments, keep quoted strings intact
  let text = '';
  let depth = 0;
  let quoted = false;
  const s = String(header || '');
  for (let i = 0; i < s.length; i++) {
    const ch = s[i];
    if (quoted) {
      text += ch;
      if (ch === '\\' && i + 1 < s.length) text += s[++i];
      else if (ch === '"') quoted = false;
    } else if (depth > 0) {
      if (ch === '\\') i++;
      else if (ch === '(') depth++;
      else if (ch === ')') depth--;
    } else if (ch === '(') {
      depth = 1;
      text += ' ';
    } else {
      if (ch === '"') quoted = true;
      text += ch;
    }
  }

  // 2) Split into "method=result prop=value ..." blocks at semicolons outside quotes
  const blocks = [];
  let cur = '';
  quoted = false;
  for (let i = 0; i < text.length; i++) {
    const ch = text[i];
    if (ch === '"' && text[i - 1] !== '\\') quoted = !quoted;
    if (ch === ';' && !quoted) {
      blocks.push(cur);
      cur = '';
    } else cur += ch;
  }
  blocks.push(cur);

  // 3) Each block: the first token is method=result (the authserv-id block has none), the rest are properties
  const TOKEN = /([a-z0-9_.-]+(?:\/[0-9]+)?)\s*=\s*("(?:[^"\\]|\\.)*"|[^\s";]+)/gi;
  const out = [];
  for (const block of blocks) {
    const tokens = [...block.trim().matchAll(TOKEN)];
    if (!tokens.length || tokens[0].index !== 0) continue; // authserv-id or junk
    const unquote = (v) => (v.startsWith('"') ? v.slice(1, -1).replace(/\\(.)/g, '$1') : v).toLowerCase();
    const method = tokens[0][1].toLowerCase().replace(/\/[0-9]+$/, '');
    const props = {};
    for (const t of tokens.slice(1)) {
      const key = t[1].toLowerCase();
      if (!(key in props)) props[key] = unquote(t[2]);
    }
    out.push({ method, result: unquote(tokens[0][2]), props });
  }
  return out;
}

/** Domain part of header.d / header.i / header.from ("@mail.example.com", "user@example.com", "example.com"). */
function domainOf(value) {
  if (!value) return null;
  return registrable(String(value).split('@').pop());
}

/**
 * Prüft, ob die Absenderdomain einer Mail echt ist (Schutz gegen gefälschte "From:"-Zeilen).
 * Maßgeblich ist der OBERSTE Authentication-Results-Header – den hat der eigene Mailanbieter
 * (Gmail/Outlook) gesetzt; tiefere Header kann ein Absender selbst hineinschreiben.
 * @param {string[]} authResults  Authentication-Results-Header, oberster zuerst
 * @param {string} fromDomain     registrierbare Domain des Absenders
 */
function senderVerified(authResults, fromDomain) {
  if (!fromDomain || !authResults || !authResults.length) return false;
  const results = parseAuthResults(authResults[0]);
  const aligned = (r, key) => domainOf(r.props[key]) === fromDomain;

  // dmarc=pass header.from=example.com
  if (results.some((r) => r.method === 'dmarc' && r.result === 'pass' && aligned(r, 'header.from'))) return true;
  // dkim=pass header.d=example.com  oder  header.i=@mail.example.com (relaxed alignment: same registrable domain)
  if (results.some((r) => r.method === 'dkim' && r.result === 'pass' && (aligned(r, 'header.d') || aligned(r, 'header.i')))) return true;
  // Microsoft schreibt bei eigenen Systemen teils nur "dmarc=bestguesspass" plus "compauth=pass"
  const compauth = results.some((r) => r.method === 'compauth' && r.result === 'pass');
  const bestGuess = results.some((r) => r.method === 'dmarc' && r.result === 'bestguesspass' && aligned(r, 'header.from'));
  return compauth && bestGuess;
}

module.exports = { senderVerified, parseAuthResults };
  root.CAMailAuth = module.exports;
})(typeof self !== 'undefined' ? self : globalThis, typeof require === 'function' ? require : null);
if (typeof module !== 'undefined' && module.exports) module.exports = (typeof self !== 'undefined' ? self : globalThis).CAMailAuth;
