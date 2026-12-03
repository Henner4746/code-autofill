'use strict';

const { EventEmitter } = require('node:events');
const crypto = require('node:crypto');

const TTL_MS = 10 * 60 * 1000; // Codes verfallen nach 10 Minuten (nur im Arbeitsspeicher)

class CodeStore extends EventEmitter {
  constructor() {
    super();
    /** @type {Map<string, object>} */
    this.codes = new Map();
    this.seen = new Set(); // Doppelte vermeiden (gleiche Nachricht aus IDLE + Polling)
    setInterval(() => this.prune(), 30_000).unref();
  }

  /**
   * @param {{code:string, source:string, from:string, service?:object|null, domains:string[],
   *          receivedAt?:number, confidence:number, preview?:string, dedupeKey?:string}} entry
   */
  add(entry) {
    const key = entry.dedupeKey || `${entry.source}|${entry.code}|${entry.from}`;
    if (this.seen.has(key)) return null;
    this.seen.add(key);
    if (this.seen.size > 2000) this.seen = new Set([...this.seen].slice(-1000));

    const receivedAt = entry.receivedAt || Date.now();
    if (Date.now() - receivedAt > TTL_MS) return null; // zu alt

    const item = {
      id: crypto.randomUUID(),
      code: entry.code,
      source: entry.source,
      from: entry.from,
      serviceId: entry.service ? entry.service.id : null,
      serviceName: entry.service ? entry.service.name : null,
      domains: entry.domains || [],
      autoSubmit: !!entry.autoSubmit,
      confidence: entry.confidence,
      preview: entry.preview || '',
      receivedAt,
      expiresAt: receivedAt + TTL_MS,
      used: false,
    };
    this.codes.set(item.id, item);
    this.emit('code', item);
    return item;
  }

  markUsed(id) {
    const c = this.codes.get(id);
    if (c) {
      c.used = true;
      this.emit('used', c);
    }
    return c;
  }

  recent() {
    this.prune();
    return [...this.codes.values()].sort((a, b) => b.receivedAt - a.receivedAt);
  }

  prune() {
    const now = Date.now();
    for (const [id, c] of this.codes) if (c.expiresAt < now) this.codes.delete(id);
  }
}

module.exports = { CodeStore, TTL_MS };
