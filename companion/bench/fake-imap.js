'use strict';

// A stand-in for imapflow's ImapFlow, used by test/gmail.test.js and the "Gmail" section of bench.js (it lives here
// because every .js file under test/ is run as a test file). It serves raw RFC 822 messages the way Gmail answers
// IMAP: BODYSTRUCTURE, HEADER.FIELDS, BODY[n], BODY[n.MIME], BODY[TEXT], BODY[n.HEADER], partial fetches <0.max>
// and X-GM-LABELS, in the shapes imapflow returns (bodyParts keys in lower case, labels as a Set). It counts the
// bytes it hands out, so a test or the benchmark can tell what a real server would have sent.
//
//   const server = new FakeGmail();
//   server.add('\\All', rawMessage, { labels: ['\\Inbox'], internalDate: new Date() });
//   startGmail({ ..., ImapClient: server.ImapFlow });
//   server.deliver('\\All', rawMessage);   // adds it and emits 'exists' on the clients that have the folder open

const { EventEmitter } = require('node:events');

// ----------------------------------------------------------------------------------------------- MIME parsing

function splitHeader(buf) {
  let i = buf.indexOf('\r\n\r\n');
  let sep = 4;
  if (i < 0) {
    i = buf.indexOf('\n\n');
    sep = 2;
  }
  if (i < 0) return { header: buf, body: Buffer.alloc(0) };
  return { header: buf.subarray(0, i + sep), body: buf.subarray(i + sep) };
}

/** Header fields of a header block: [{name, raw}] in order, raw with folded lines and its line end. */
function fields(header) {
  const s = header.toString('latin1');
  const out = [];
  for (const raw of s.split(/(?<=\n)(?![ \t])/)) {
    const m = /^([^:\s]+)\s*:/.exec(raw);
    if (m) out.push({ name: m[1].toLowerCase(), raw });
  }
  return out;
}

function headerValue(header, name) {
  const f = fields(header).find((x) => x.name === name);
  return f ? f.raw.slice(f.raw.indexOf(':') + 1).replace(/\r?\n[ \t]+/g, ' ').trim() : '';
}

/** "text/plain; charset=utf-8; name=\"a b\"" -> { value: 'text/plain', params: { charset: 'utf-8', name: 'a b' } } */
function parseStructured(value) {
  const [head, ...rest] = value.split(/;(?=(?:[^"]*"[^"]*")*[^"]*$)/);
  const params = {};
  for (const p of rest) {
    const m = /^\s*([^=\s]+)\s*=\s*("((?:[^"\\]|\\.)*)"|[^\s;]*)/.exec(p);
    if (m) params[m[1].toLowerCase()] = m[3] !== undefined ? m[3].replace(/\\(.)/g, '$1') : m[2];
  }
  return { value: head.trim().toLowerCase(), params };
}

/** One MIME entity: header, body (still transfer-encoded), type, children of a multipart, embedded message. */
function parseEntity(buf, defaultType = 'text/plain') {
  const { header, body } = splitHeader(buf);
  const ct = parseStructured(headerValue(header, 'content-type') || defaultType);
  const cd = headerValue(header, 'content-disposition');
  const e = {
    header,
    body,
    type: ct.value || defaultType,
    params: ct.params,
    encoding: (headerValue(header, 'content-transfer-encoding') || '7bit').toLowerCase(),
    disposition: cd ? parseStructured(cd) : null,
  };
  if (e.type.startsWith('multipart/') && ct.params.boundary) {
    const childType = e.type === 'multipart/digest' ? 'message/rfc822' : 'text/plain';
    e.children = splitMultipart(body, ct.params.boundary).map((b) => parseEntity(b, childType));
  } else if (e.type === 'message/rfc822') {
    e.embedded = parseEntity(body);
  }
  return e;
}

function splitMultipart(body, boundary) {
  const s = body.toString('latin1');
  const delim = `--${boundary}`;
  const parts = [];
  let pos = s.startsWith(delim) ? 0 : s.indexOf(`\n${delim}`) + 1;
  if (pos <= 0 && !s.startsWith(delim)) return parts;
  for (;;) {
    const lineEnd = s.indexOf('\n', pos);
    if (s.startsWith(`${delim}--`, pos) || lineEnd < 0) break;
    const start = lineEnd + 1;
    const next = s.indexOf(`\n${delim}`, start);
    if (next < 0) break;
    const end = next > 0 && s[next - 1] === '\r' ? next - 1 : next;
    parts.push(body.subarray(start, end));
    pos = next + 1;
  }
  return parts;
}

// -------------------------------------------------------------------------------- BODYSTRUCTURE and sections

/** imapflow's parsed BODYSTRUCTURE for an entity (part numbers as imapflow gives them). */
function structure(e, part) {
  const node = {};
  if (part) node.part = part;
  node.type = e.type;
  if (Object.keys(e.params).length) node.parameters = { ...e.params };
  if (e.children) {
    node.childNodes = e.children.map((c, i) => structure(c, part ? `${part}.${i + 1}` : String(i + 1)));
  } else {
    node.encoding = e.encoding;
    node.size = e.body.length;
    if (e.embedded) node.childNodes = [structure(e.embedded, part)];
  }
  if (e.disposition) {
    node.disposition = e.disposition.value;
    if (Object.keys(e.disposition.params).length) node.dispositionParameters = { ...e.disposition.params };
  }
  return node;
}

/** The entity a part number names (RFC 3501 6.4.5), or null. */
function resolve(root, numbers) {
  let cur = root;
  for (const n of numbers) {
    if (cur.embedded) cur = cur.embedded;
    if (cur.children) cur = cur.children[n - 1];
    else if (n !== 1) return null;
    if (!cur) return null;
  }
  return cur;
}

/** BODY[section] of a message, or null. */
function section(root, raw, key) {
  const k = key.toUpperCase();
  if (k === '') return raw;
  if (k === 'HEADER') return root.header;
  if (k === 'TEXT') return root.body;
  const m = /^(\d+(?:\.\d+)*)(?:\.(MIME|HEADER|TEXT))?$/.exec(k);
  if (!m) return null;
  const e = resolve(root, m[1].split('.').map(Number));
  if (!e) return null;
  if (m[2] === 'MIME') return e.header;
  if (m[2] === 'HEADER') return e.embedded ? e.embedded.header : null;
  if (m[2] === 'TEXT') return e.embedded ? e.embedded.body : null;
  return e.body;
}

function headerFields(root, names) {
  const want = new Set(names.map((n) => n.toLowerCase()));
  const kept = fields(root.header).filter((f) => want.has(f.name));
  return Buffer.from(kept.map((f) => f.raw).join('') + '\r\n', 'latin1');
}

// --------------------------------------------------------------------------------------------------- server

// Parsed once per source buffer: the benchmark delivers the same large message many times, and the server's own
// parsing must not count as work of the client
const parsedCache = new WeakMap();
function parsed(source) {
  let p = parsedCache.get(source);
  if (!p) parsedCache.set(source, (p = parseEntity(source)));
  return p;
}

class FakeGmail {
  constructor({ uidValidity = 7 } = {}) {
    this.folders = new Map([
      ['\\All', { path: '[Gmail]/All Mail', specialUse: '\\All', uidValidity, uidNext: 1, messages: [] }],
      ['\\Junk', { path: '[Gmail]/Spam', specialUse: '\\Junk', uidValidity, uidNext: 1, messages: [] }],
    ]);
    this.clients = new Set();
    this.bytesSent = 0;
    this.fetches = []; // { folder, range, query }
    this.pending = 0; // FETCH commands not answered yet
    const server = this;
    this.ImapFlow = class extends FakeClient {
      constructor(options) {
        super(server, options);
      }
    };
  }

  /** Adds a message without telling the clients (e.g. before they connect). Returns its UID. */
  add(specialUse, raw, { labels = ['\\Inbox'], internalDate = new Date() } = {}) {
    const folder = this.folders.get(specialUse);
    const source = Buffer.isBuffer(raw) ? raw : Buffer.from(raw, 'utf8');
    const msg = { uid: folder.uidNext++, source, labels: new Set(labels), internalDate, parsed: null };
    folder.messages.push(msg);
    return msg.uid;
  }

  /** Adds a message and lets the clients that have the folder open know (IMAP EXISTS during IDLE). */
  deliver(specialUse, raw, opts) {
    const uid = this.add(specialUse, raw, opts);
    for (const c of this.clients) {
      if (c.folder && c.folder.specialUse === specialUse) setImmediate(() => c.emit('exists', { path: c.folder.path }));
    }
    return uid;
  }

  resetCounters() {
    this.bytesSent = 0;
    this.fetches = [];
  }
}

class FakeClient extends EventEmitter {
  constructor(server, options) {
    super();
    this.server = server;
    this.options = options;
    this.usable = false;
    this.mailbox = false;
    this.folder = null;
  }

  async connect() {
    this.usable = true;
    this.server.clients.add(this);
  }

  async list() {
    return [...this.server.folders.values()].map((f) => ({ path: f.path, specialUse: f.specialUse }));
  }

  async mailboxOpen(path) {
    this.folder = [...this.server.folders.values()].find((f) => f.path === path);
    this.mailbox = { path, uidValidity: BigInt(this.folder.uidValidity), uidNext: this.folder.uidNext, exists: this.folder.messages.length };
    return this.mailbox;
  }

  async getMailboxLock() {
    return { release() {} };
  }

  async search(query) {
    const after = Number(/after:(\d+)/.exec(query.gmraw || '')?.[1] || 0);
    return this.folder.messages.filter((m) => m.internalDate.getTime() / 1000 > after).map((m) => m.uid);
  }

  async noop() {}

  async logout() {
    this.close();
  }

  close() {
    if (!this.usable) return;
    this.usable = false;
    this.server.clients.delete(this);
    setImmediate(() => this.emit('close'));
  }

  select(range) {
    const msgs = this.folder.messages;
    if (Array.isArray(range)) return msgs.filter((m) => range.includes(m.uid));
    const r = String(range);
    const span = /^(\d+):(\d+|\*)$/.exec(r);
    if (span) {
      const hi = span[2] === '*' ? Infinity : Number(span[2]);
      const hits = msgs.filter((m) => m.uid >= Number(span[1]) && m.uid <= hi);
      // "n:*" always matches the highest message, even when n is above it (RFC 3501); "n:m" has no such rule
      return hits.length || !msgs.length || span[2] !== '*' ? hits : [msgs[msgs.length - 1]];
    }
    const set = new Set(r.split(',').map(Number));
    return msgs.filter((m) => set.has(m.uid));
  }

  row(msg, query) {
    const server = this.server;
    const copy = (buf) => {
      // a real client allocates what arrives over the network
      server.bytesSent += buf.length;
      return Buffer.from(buf);
    };
    const partial = (buf, spec) => (spec && typeof spec === 'object' && spec.maxLength ? buf.subarray(spec.start || 0, (spec.start || 0) + spec.maxLength) : buf);
    if (!msg.parsed && (query.bodyStructure || query.headers || query.bodyParts)) msg.parsed = parsed(msg.source);
    const out = { seq: this.folder.messages.indexOf(msg) + 1, uid: msg.uid };
    if (query.labels) out.labels = new Set(msg.labels);
    if (query.internalDate) out.internalDate = msg.internalDate;
    if (query.bodyStructure) {
      out.bodyStructure = structure(msg.parsed, '');
      server.bytesSent += JSON.stringify(out.bodyStructure).length;
    }
    if (query.source) out.source = copy(partial(msg.source, query.source));
    if (query.headers) out.headers = copy(Array.isArray(query.headers) ? headerFields(msg.parsed, query.headers) : msg.parsed.header);
    if (query.bodyParts) {
      out.bodyParts = new Map();
      for (const p of query.bodyParts) {
        const key = typeof p === 'string' ? p : p.key;
        const buf = section(msg.parsed, msg.source, key);
        if (buf) out.bodyParts.set(key.toLowerCase(), copy(partial(buf, p)));
      }
    }
    return out;
  }

  async fetchAll(range, query) {
    this.server.fetches.push({ folder: this.folder.specialUse, range, query });
    this.server.pending++;
    await new Promise(setImmediate);
    try {
      return this.select(range).map((m) => this.row(m, query));
    } finally {
      this.server.pending--;
    }
  }

  async fetchOne(uid, query) {
    const [row] = await this.fetchAll(String(uid), query);
    return row || false;
  }
}

module.exports = { FakeGmail, parseEntity, structure, section, parsed };
