'use strict';

const crypto = require('node:crypto');
const { simpleParser } = require('mailparser');

/**
 * Reads only what the code search needs from a Gmail message instead of the whole message with its attachments.
 *
 * The first FETCH (META_QUERY) asks for UID, labels, INTERNALDATE, BODYSTRUCTURE and the first WHOLE_BELOW bytes of
 * the message. A message shorter than that (most code mails) has then arrived whole and is read as it is: one round
 * trip, as before. For a longer one, planBody() picks from the BODYSTRUCTURE the parts mailparser turns into
 * mail.text / mail.html (inline text/plain, text/html and message/delivery-status parts, inline embedded messages),
 * and a second FETCH loads a few header fields and only those parts, each capped at PART_CAP bytes (text/html parts
 * at HTML_PART_CAP). buildSource() puts them back together into a small RFC 822 message with the same MIME tree minus
 * the attachments, which simpleParser
 * reads to the same from, subject, Authentication-Results and text as the whole message: mailparser never takes text
 * from an attachment, so leaving them out changes nothing. HTML alternatives of a text/plain part are loaded only if
 * the text turns out empty (see readMail()).
 */

// Messages shorter than this come whole with the first FETCH (a second round trip would cost more than the bytes)
const WHOLE_BELOW = 64 * 1024;
// Per text part. A code is near the top of a mail; a huge part must not stall the loop or fill the memory.
const PART_CAP = 256 * 1024;
// Per text/html part, lower: HTML is read only when there is no plain text, and html-to-text needs many times the
// size of the HTML in memory (converting a 256 KB part took about 40 MB more RSS, a 64 KB one about 7 MB).
// 128 KB still reaches a code placed after a large <style> block in the head of an HTML-only mail.
const HTML_PART_CAP = 128 * 1024;
// When the server sends no usable BODYSTRUCTURE, the start of the raw message is read instead (bounded as well).
const SOURCE_CAP = 1024 * 1024;
// More text parts than this in one mail is not a real mail; the rest are left out.
const MAX_TEXT_PARTS = 32;

// Header fields of the message itself: what handle() reads (From, Subject, Date, Authentication-Results; the server
// returns them in message order, so the topmost Authentication-Results stays first) and the content fields mailparser
// needs when the message is a single part.
const ROOT_HEADERS = [
  'from',
  'subject',
  'date',
  'authentication-results',
  'mime-version',
  'content-type',
  'content-transfer-encoding',
  'content-disposition',
];

const META_QUERY = { uid: true, labels: true, internalDate: true, bodyStructure: true, source: { maxLength: WHOLE_BELOW } };

// mailparser's textTypes: parts of these types that are not attachments end up in mail.text / mail.html
const TEXT_TYPES = new Set(['text/plain', 'text/html', 'message/delivery-status']);

/** mailparser treats a part without disposition or with "inline" as body text; anything else is an attachment. */
function isInlineText(node) {
  return TEXT_TYPES.has(node.type) && (!node.disposition || node.disposition === 'inline');
}

/** mailsplit parses an attached message as part of the mail only when it is marked inline and not encoded. */
function isEmbeddedMessage(node) {
  return (
    node.type === 'message/rfc822' &&
    node.disposition === 'inline' &&
    (!node.encoding || ['7bit', '8bit', 'binary'].includes(node.encoding)) &&
    Array.isArray(node.childNodes) &&
    node.childNodes.length > 0
  );
}

/**
 * @param {object} bodyStructure  imapflow's parsed BODYSTRUCTURE
 * @param {{plainFirst?: boolean}} [opts]  plainFirst: leave out text/html parts inside a multipart/alternative when
 *   the mail has a non-empty text/plain part. mailparser never turns those into mail.text, and handle() reads
 *   mail.html only when mail.text is empty: then readMail() loads the mail again with them (plan.skipped > 0).
 * @returns {{items: Array<string|{key:string,maxLength:number}>, root: object, skipped: number}|null}  the bodyParts
 *   to fetch and the tree buildSource() writes; null for a structure this does not handle (read the raw message)
 */
function planBody(bodyStructure, { plainFirst = false } = {}) {
  if (!bodyStructure || !bodyStructure.type || bodyStructure.type === 'message/rfc822') return null;
  const items = [];
  let texts = 0;
  let skipped = 0;
  let plain = false;

  // messageRoot: null for a part inside a multipart, '' for the message itself, "n" for the message embedded in
  // part n. alternative: below a multipart/alternative (mailparser carries this down to every descendant).
  const visit = (node, messageRoot, alternative) => {
    if (/^multipart\//.test(node.type)) {
      const below = alternative || node.type === 'multipart/alternative';
      const children = (node.childNodes || []).map((c) => visit(c, null, below)).filter(Boolean);
      if (!children.length && messageRoot === null) return null;
      return { kind: 'multipart', type: node.type, children };
    }
    if (messageRoot === null && isEmbeddedMessage(node)) {
      // Kept even without text: mailparser writes the embedded From/Subject/Date lines into the text
      const body = visit(node.childNodes[0], node.part, alternative);
      items.push(`${node.part}.MIME`, `${node.part}.HEADER`);
      return { kind: 'message', node, mimeKey: `${node.part}.mime`, headerKey: `${node.part}.header`, body };
    }
    let text = isInlineText(node) && texts < MAX_TEXT_PARTS;
    if (text && plainFirst && alternative && node.type === 'text/html') {
      text = false;
      skipped++;
    }
    if (!text && messageRoot === null) return null; // attachment: left out
    let bodyKey = null;
    if (text) {
      texts++;
      if (node.type === 'text/plain' && node.size > 0) plain = true;
      bodyKey = messageRoot === null ? node.part : messageRoot ? `${messageRoot}.TEXT` : 'TEXT';
      items.push({ key: bodyKey, maxLength: node.type === 'text/html' ? HTML_PART_CAP : PART_CAP });
    }
    // The content header of a message root is part of the message header; any other part has its own
    let mimeKey = null;
    if (messageRoot === null) {
      mimeKey = `${node.part}.mime`;
      items.push(`${node.part}.MIME`);
    }
    return { kind: 'leaf', node, mimeKey, bodyKey: bodyKey && bodyKey.toLowerCase() };
  };

  const root = visit(bodyStructure, '', false);
  // Without a text/plain part the HTML would be needed anyway: no point in a second round trip
  if (skipped && !plain) return planBody(bodyStructure);
  return { items, root, skipped };
}

const CRLF = Buffer.from('\r\n');

/** A header block without its blank line, ending in one CRLF (or empty). Bytes are kept as they are. */
function headerBlock(buf) {
  let s = Buffer.isBuffer(buf) ? buf.toString('latin1') : String(buf || '');
  s = s.replace(/[\r\n]+$/, '');
  return s ? s + '\r\n' : '';
}

/** Replaces every Content-Type field (with its folded lines) of a header block by one with the given value. */
function withContentType(block, value) {
  const kept = block
    .split(/\r?\n(?![ \t])/)
    .filter((field) => field && !/^content-type\s*:/i.test(field));
  return [...kept, `Content-Type: ${value}`].join('\r\n') + '\r\n';
}

const quote = (v) => `"${String(v).replace(/(["\\])/g, '\\$1')}"`;
const params = (p) =>
  Object.entries(p || {})
    .map(([k, v]) => `; ${k}=${quote(v)}`)
    .join('');

/** Content header written from the BODYSTRUCTURE, for a server that answers a .MIME section with nothing. */
function synthesizeHeader(node) {
  let h = `Content-Type: ${node.type}${params(node.parameters)}\r\n`;
  if (node.encoding) h += `Content-Transfer-Encoding: ${node.encoding}\r\n`;
  if (node.disposition) h += `Content-Disposition: ${node.disposition}${params(node.dispositionParameters)}\r\n`;
  return Buffer.from(h, 'utf8').toString('latin1');
}

/**
 * @param {Buffer} rootHeader  the header fields from META_QUERY
 * @param {{root: object}} plan  from planBody()
 * @param {Map<string, Buffer>} parts  imapflow's bodyParts of the second FETCH (keys in lower case)
 * @returns {Buffer} a message simpleParser reads like the original one
 */
function buildSource(rootHeader, plan, parts) {
  const out = [];
  const push = (s) => out.push(Buffer.isBuffer(s) ? s : Buffer.from(s, 'latin1'));
  const part = (key) => (key && parts && parts.get(key)) || null;

  const entity = (block, node) => {
    if (node.kind === 'multipart') {
      const boundary = `----=_codehop_${crypto.randomBytes(12).toString('hex')}`;
      push(withContentType(block, `${node.type}; boundary="${boundary}"`));
      push(CRLF);
      for (const child of node.children) {
        push(`--${boundary}\r\n`);
        let childBlock = '';
        if (child.kind !== 'multipart') {
          const mime = part(child.mimeKey);
          childBlock = mime && mime.length ? headerBlock(mime) : synthesizeHeader(child.node);
        }
        entity(childBlock, child);
        push(CRLF);
      }
      push(`--${boundary}--\r\n`);
    } else if (node.kind === 'message') {
      push(block);
      push(CRLF);
      entity(headerBlock(part(node.headerKey)), node.body);
    } else {
      push(block);
      push(CRLF);
      const body = part(node.bodyKey);
      if (body) push(body);
    }
  };

  entity(headerBlock(rootHeader), plan.root);
  return Buffer.concat(out);
}

/**
 * Loads what simpleParser needs of message m and returns it as one RFC 822 message.
 * @param {import('imapflow').ImapFlow} client  with the message's mailbox open
 * @param {object|null} plan  from planBody(m.bodyStructure, ...); null: read the start of the raw message
 */
async function fetchSource(client, m, plan) {
  const uid = String(m.uid);
  if (!plan) {
    const r = await client.fetchOne(uid, { uid: true, source: { maxLength: SOURCE_CAP } }, { uid: true });
    return (r && r.source) || Buffer.alloc(0);
  }
  const r = await client.fetchOne(uid, { uid: true, headers: ROOT_HEADERS, bodyParts: plan.items }, { uid: true });
  return buildSource(r && r.headers, plan, (r && r.bodyParts) || new Map());
}

const PARSE_OPTIONS = { skipImageLinks: true, skipTextToHtml: true };

/**
 * Reads message m (a row of META_QUERY) with simpleParser. The result has the from, subject, headers, text and
 * (when text is empty) html simpleParser gives for the whole message, except that a text part beyond PART_CAP bytes
 * is cut.
 * @param {import('imapflow').ImapFlow} client  with the message's mailbox open
 * @param {{wholeBelow?: number}} [opts]  for tests: 0 takes the part-by-part path for every message
 */
async function readMail(client, m, { wholeBelow = WHOLE_BELOW } = {}) {
  // Fewer bytes than asked for: the first FETCH brought the whole message
  if (m.source && m.source.length < Math.min(wholeBelow, WHOLE_BELOW)) return simpleParser(m.source, PARSE_OPTIONS);
  const plan = planBody(m.bodyStructure, { plainFirst: true });
  const mail = await simpleParser(await fetchSource(client, m, plan), PARSE_OPTIONS);
  if (mail.text || !plan || !plan.skipped) return mail;
  // The text/plain parts were empty after all: load the HTML alternatives too
  return simpleParser(await fetchSource(client, m, planBody(m.bodyStructure)), PARSE_OPTIONS);
}

module.exports = { META_QUERY, ROOT_HEADERS, WHOLE_BELOW, PART_CAP, HTML_PART_CAP, SOURCE_CAP, MAX_TEXT_PARTS, planBody, buildSource, fetchSource, readMail };
