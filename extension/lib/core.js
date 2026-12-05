'use strict';

// The extension's rules, from codehop-core (rust/crates/codehop-core) compiled to WebAssembly (wasm/, built by
// scripts/build-wasm.js): code extraction, the sender check, the service list, origin binding (full Public Suffix
// List), the trust policy, Gmail/Graph mail parsing and the mail burst. This file only converts between JavaScript
// values and the module's JSON text. Loaded after wasm/codehop_wasm.js in the service worker (importScripts);
// the Node tests build it with create() from test/core-node.js. Sets self.CACore.
//
// The module is instantiated asynchronously (a service worker cannot fetch synchronously): CACore.init(url)
// returns a promise, and no function may be called before it resolved.

(function (root) {
  function create(wb) {
    const json = (s) => (s ? JSON.parse(s) : null);
    const str = (v) => JSON.stringify(v === undefined ? null : v);
    const text = (v) => (v == null ? '' : String(v));
    const time = (t) => (Number.isFinite(t) ? t : Date.now());
    const opt = (v) => (v === undefined ? null : v);
    const settings = (s = {}) => str({ ...s, now: time(s.now) });
    const list = (v) => str(Array.isArray(v) ? v : []);

    const api = {
      ready: null,
      /** Milliseconds the module took to load and instantiate (diagnostics, scripts/bench) */
      initMs: null,
      /** Instantiate the module (url or bytes); resolves to this object. Repeated calls share the first promise. */
      init(source) {
        if (!api.ready) {
          const t0 = performance.now();
          api.ready = Promise.resolve(wb({ module_or_path: source })).then(() => {
            api.initMs = performance.now() - t0;
            return api;
          });
        }
        return api.ready;
      },

      // ---------------------------------------------------------------- codes in text and mail
      /** The code in a text: { code, confidence, kind, originDomain? } or null */
      extractCode: (t, now) => json(wb.extractCode(text(t), time(now))),
      /** The code in a message's subject and body */
      findCode: (msg, now) => json(wb.findCode(str(msg), time(now))),
      /** Gmail messages.get (format=full) -> { source, id, from, fromName, subject, text, receivedAt, authResults, spam, skip } */
      parseGmail: (m, now) => json(wb.parseGmail(str(m), time(now))),
      /** Graph message -> message; `spam`: listed from Junk Email */
      parseGraph: (m, spam, now) => json(wb.parseGraph(str(m), !!spam, time(now))),
      /** Gmail history.list page -> { ids, historyId } */
      gmailHistory: (r) => json(wb.gmailHistory(str(r))),
      /** Authentication-Results values of a [{ name, value }] header list */
      authResultsFromHeaders: (headers) => json(wb.authResultsFromHeaders(list(headers))),
      /** Does the topmost Authentication-Results header confirm the sender domain? */
      senderVerified: (authResults, fromDomain) => wb.senderVerified(list(authResults), fromDomain == null ? undefined : String(fromDomain)),
      /** Message -> the extension's code object (service, login domains, trust flags), or null without a code */
      buildCode: (msg, found, now, ttlMs = 10 * 60_000) => json(wb.buildCode(str(msg), str(opt(found)), time(now), ttlMs)),

      // ---------------------------------------------------------------- origin binding
      registrable: (hostOrDomain) => opt(wb.registrable(text(hostOrDomain))),
      hostOf: (pageUrl) => wb.hostOf(text(pageUrl)),
      siteOf: (pageUrl) => opt(wb.siteOf(text(pageUrl))),
      siteListed: (pageUrl, sites) => wb.siteListed(text(pageUrl), list(sites)),
      matchesHere: (code, pageUrl) => wb.matchesHere(str(code), text(pageUrl)),
      foreignHere: (code, pageUrl) => wb.foreignHere(str(code), text(pageUrl)),
      displayCode: (code, pageUrl) => wb.displayCode(str(code), text(pageUrl)),
      maskCode: (value) => wb.maskCode(text(value)),
      groupCode: (value) => json(wb.groupCode(text(value))),
      isFinance: (code) => wb.isFinance(str(code)),
      /** @param {{now?:number, maxAgeMs?:number}} [s] */
      shouldAutoFill: (code, pageUrl, s) => wb.shouldAutoFill(str(code), text(pageUrl), settings(s)),
      /** @param {{now?:number, autoSubmit?:boolean, noAutoSubmitSites?:string[], maxAgeMs?:number}} [s] */
      shouldAutoSubmit: (code, pageUrl, s) => wb.shouldAutoSubmit(str(code), text(pageUrl), settings(s)),
      /**
       * Everything a page shows of these codes: { site, codes: [{ match, foreign, display, masked, groups, autoFill,
       * autoSubmit, deadline }] } in the order of `codes`.
       */
      pageView: (codes, pageUrl, s) => json(wb.pageView(list(codes), text(pageUrl), settings(s))),

      // ---------------------------------------------------------------- the worker's codes and the mail burst
      /** Still kept: before its deadline and received less than 10 minutes ago */
      codeAlive: (code, now) => wb.codeAlive(str(code), time(now)),
      /** The code as the OS notification shows it ("12••••" for spam or unverified codes) */
      notificationCode: (code) => wb.notificationCode(str(code)),
      waitingDomains: (hosts) => json(wb.waitingDomains(list(hosts))),
      endsBurst: (code, waiting) => wb.endsBurst(str(opt(code)), list(waiting)),
      /** @param {{until:number, found:boolean}|null} state */
      shouldPoll: (state, now) => wb.shouldPoll(str(state ? { until: state.until, found: !!state.found } : null), time(now)),
    };
    return api;
  }

  // In the service worker wasm/codehop_wasm.js was loaded first and defined wasm_bindgen
  // eslint-disable-next-line no-undef
  if (typeof wasm_bindgen !== 'undefined') root.CACore = create(wasm_bindgen);
  if (typeof module !== 'undefined' && module.exports) module.exports = { create };
})(typeof self !== 'undefined' ? self : globalThis);
