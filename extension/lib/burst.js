'use strict';

// Pure decisions for the mail burst (background.js polls the mailboxes while a page shows a code field).
// A burst keeps polling until a code arrives that belongs to a waiting tab's site, or until it times out.
// An unrelated code (for example a newsletter login code for another service) no longer ends it.
// Runs in the service worker (self.CABurst) and under Node (tests).

(function (root) {
  function registrableFn() {
    const p = root.CAPipeline || (typeof require === 'function' ? require('./pipeline.js') : null);
    if (!p || typeof p.registrable !== 'function') throw new Error('lib/pipeline.js not loaded');
    return p.registrable;
  }

  /** Registrable domains of the tabs that wait for a code (hosts without one, such as IP addresses, are left out) */
  function waitingDomains(hosts) {
    const registrable = registrableFn();
    return [...new Set((hosts || []).map((h) => registrable(h)).filter(Boolean))];
  }

  /** Does this code belong to one of the waiting sites? Compared by registrable domain on both sides. */
  function codeMatches(code, domains) {
    if (!code || !domains || !domains.length) return false;
    const registrable = registrableFn();
    const wanted = new Set(domains);
    return (code.domains || []).some((d) => wanted.has(registrable(d)));
  }

  /**
   * Does a newly arrived code end the burst?
   * Without any waiting site that has a registrable domain there is nothing to match against,
   * so any code ends it (the previous behaviour).
   */
  function endsBurst(code, domains) {
    if (!code) return false;
    if (!domains || !domains.length) return true;
    return codeMatches(code, domains);
  }

  /** Should the poll loop run another round? */
  function shouldPoll(state, now) {
    return !!state && !state.found && now <= state.until;
  }

  const api = { waitingDomains, codeMatches, endsBurst, shouldPoll };
  root.CABurst = api;
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
})(typeof self !== 'undefined' ? self : globalThis);
