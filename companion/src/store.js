'use strict';

const { EventEmitter } = require('node:events');
const crypto = require('node:crypto');

const TTL_MS = 10 * 60 * 1000; // Codes expire after 10 minutes (kept in memory only)

class CodeStore extends EventEmitter {
  /**
   * @param {{now?: () => number}} [opts]  now: clock in ms, injectable for tests (default Date.now)
   */
  constructor({ now = Date.now } = {}) {
    super();
    this.now = now;
    /** @type {Map<string, object>} */
    this.codes = new Map();
    // Avoids duplicates (the same message from IDLE and from polling). Keys are hashed because they contain the code,
    // and they expire together with the code, so nothing about a code outlives its 10 minutes.
    /** @type {Map<string, number>} hashed key -> expiresAt */
    this.seen = new Map();
    setInterval(() => this.prune(), 30_000).unref();
  }

  /**
   * @param {{code:string, source:string, from:string, service?:object|null, domains:string[],
   *          receivedAt?:number, confidence:number, autoSubmit?:boolean, finance?:boolean, dedupeKey?:string}} entry
   *   Only the fields below are kept. Message text (subject, body or a preview of them) is never stored.
   */
  add(entry) {
    const now = this.now();
    this.prune(now);
    const key = crypto
      .createHash('sha256')
      .update(entry.dedupeKey || `${entry.source}|${entry.code}|${entry.from}`)
      .digest('base64url');
    if (this.seen.has(key)) return null;

    // A timestamp from the future (wrong phone clock) must not stretch the 10 minutes
    const receivedAt = Math.min(entry.receivedAt || now, now);
    if (now - receivedAt >= TTL_MS) return null; // too old

    const expiresAt = receivedAt + TTL_MS;
    this.seen.set(key, expiresAt);
    if (this.seen.size > 2000) this.seen = new Map([...this.seen].slice(-1000));

    const item = {
      id: crypto.randomUUID(),
      code: entry.code,
      source: entry.source,
      from: entry.from,
      serviceId: entry.service ? entry.service.id : null,
      serviceName: entry.service ? entry.service.name : null,
      domains: entry.domains || [],
      autoSubmit: !!entry.autoSubmit,
      // Bank/payment service or TAN wording: clients never use such a code without a click
      finance: !!entry.finance,
      confidence: entry.confidence,
      receivedAt,
      // When the code reached this store; receivedAt is the provider's time and can be seconds older (long-poll `since`)
      addedAt: now,
      expiresAt,
      used: false,
      usedAt: null,
    };
    this.codes.set(item.id, item);
    this.emit('code', item);
    return item;
  }

  /**
   * Mark a code as used. Idempotent: only the first call for a code sets usedAt and emits 'used', later calls
   * return the same item without an event. A used code still expires at expiresAt like any other.
   * @param {string} id
   * @returns {object|undefined} the item, or undefined when the id is unknown or already expired
   */
  markUsed(id) {
    const now = this.now();
    this.prune(now);
    const c = this.codes.get(id);
    if (c && !c.used) {
      c.used = true;
      c.usedAt = now;
      this.emit('used', c);
    }
    return c;
  }

  recent() {
    this.prune();
    return [...this.codes.values()].sort((a, b) => b.receivedAt - a.receivedAt);
  }

  prune(now = this.now()) {
    for (const [id, c] of this.codes) if (c.expiresAt <= now) this.codes.delete(id);
    for (const [k, exp] of this.seen) if (exp <= now) this.seen.delete(k);
  }
}

module.exports = { CodeStore, TTL_MS };
