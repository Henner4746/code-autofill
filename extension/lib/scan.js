'use strict';

// When the content script looks for code fields again, and where. Pure decisions over MutationRecords plus a
// tracker of the open shadow roots of custom elements, so the observer does not rescan the whole page for
// every class or style change of a busy page, and a rescan never walks every element for shadow roots.
// Loaded before content.js through the manifest; also runs under Node (tests). Sets self.CAScan.

(function (root) {
  const ELEMENT_NODE = 1;
  const OWN_TAGS = new Set(['code-autofill-bar']); // our own suggestion bar never triggers a rescan
  const FIELD_TAGS = new Set(['input', 'iframe']);
  // Attribute changes that can turn an input into a code field (class and style are deliberately not here)
  const FIELD_ATTRIBUTES = new Set(['type', 'autocomplete', 'hidden']);
  const BUSY_ROOTS = 1000; // more added subtrees in one tick: walk the page once per tick instead (busy page)
  const BUSY_TICKS = 5; // then look at added subtrees again
  const SETTLE_NOW = 50; // new shadow roots per look walked and observed at once; more wait for the next look
  const MAX_TAGS = 200; // custom tag names kept for the busy page's query (more: walk every element instead)
  // Defined custom elements without a shadow root may attach one a moment later (after a timeout or an async
  // import), which no observer reports: a few of them are checked again on each look for a few seconds
  const MAX_WATCH = 32;
  // Per tag, so a list of one light-DOM component (rows, cards) cannot take every slot from the code component
  const MAX_WATCH_PER_TAG = 3;
  const WATCH_MS = 8000;
  // Elements with a hyphen in their tag name: custom elements (and a few SVG elements, which the walk counts too)
  const CUSTOM_XPATH = "//*[contains(local-name(), '-')]";
  const escape = (tag) => (typeof CSS !== 'undefined' && CSS.escape ? CSS.escape(tag) : tag);

  function tagOf(node) {
    return node && typeof node.localName === 'string' ? node.localName.toLowerCase() : '';
  }

  /** Custom elements always carry a hyphen in their tag name ("my-otp-input") */
  function isCustomElement(node) {
    const tag = tagOf(node);
    return tag.includes('-') && !OWN_TAGS.has(tag);
  }

  /** Does this attribute mutation count: type/autocomplete on an input, "hidden" on something with an input */
  function fieldAttributeChange(m) {
    if (!FIELD_ATTRIBUTES.has(m.attributeName)) return false;
    // "hidden" may reveal a whole step with a code field inside, the others only matter on inputs
    if (m.attributeName !== 'hidden') return tagOf(m.target) === 'input';
    const t = m.target;
    return !!t && t.nodeType === ELEMENT_NODE && (tagOf(t) === 'input' || !!t.querySelector('input'));
  }

  /**
   * Tracks what the page added and the open shadow roots of its custom elements.
   *
   * The observers (the page's, and one for the known shadow roots) only queue added nodes (note). Once per
   * throttle tick, look() walks the queued subtrees still in the page, each element once in its life, and
   * says whether a rescan is needed: an input or iframe, or a custom element with an open shadow root
   * appeared, or an input attribute changed. Custom elements without a shadow root are no reason to rescan.
   * A rescan looks into the known shadow roots (roots()) instead of walking the page.
   *
   * A new shadow root gets one native query for inputs; it is walked (for components inside) and observed
   * (onRoot) at once, or, when a look found more than SETTLE_NOW, at the next look if its host is still there.
   * Custom elements not defined yet may get a shadow root when the page defines them, without a mutation:
   * one element per such tag is kept and checked on each look. Defined ones without a shadow root may attach
   * one later (timeout, async import), also without a mutation: up to MAX_WATCH of them are checked again on
   * each look for WATCH_MS; a tag whose element got none in that time is not watched again (light DOM tag).
   * Busy pages (more than BUSY_ROOTS added subtrees in one tick): the page's observer stops queueing; each tick
   * asks the browser for inputs and iframes not seen before and for possible hosts (custom elements not
   * defined yet, and the custom tags seen so far); the last tick of a busy spell walks every element once, so
   * components of a tag first seen during the spell are found too, BUSY_TICKS ticks later at the latest.
   *
   * @param {{onRoot?:(root:object)=>void, document?:object, now?:()=>number}} [opts] onRoot: observe this new
   *   shadow root; document: the page (defaults to the global document); now: clock in ms (tests)
   */
  function createShadowTracker(opts = {}) {
    const onRoot = opts.onRoot || (() => {});
    const doc = () => opts.document || document;
    const now = opts.now || (() => Date.now());
    const hosts = new Set(); // custom elements with an open shadow root, in the order they were found
    const definedTags = new Set(); // custom tags seen defined: their elements had their chance at a shadow root
    const undefinedTags = new Map(); // custom tag -> one element of it that was not defined yet
    const seenFields = new WeakSet(); // inputs and iframes already counted
    const customTags = new Set(); // custom tag names seen (for the busy page's query)
    const watched = new Map(); // defined custom element without a shadow root yet -> {tag, until}
    const lightTags = new Set(); // tags whose watched element got no shadow root in time: not watched again
    const perTag = new Map(); // tag -> elements of it being watched now
    let candidates = null; // ':not(:defined),x-a,x-b', rebuilt when a tag was added
    let young = []; // hosts not walked and observed yet
    let queued = [];
    let attrChanged = false;
    let fullPass = false; // busy page: the page's additions are not queued, walkAll() at each tick
    let busyTicks = 0;

    /** A custom element with an open shadow root becomes a host; one without may get one when defined */
    function checkCustom(el, tag) {
      if (!customTags.has(tag) && customTags.size < MAX_TAGS) {
        customTags.add(tag);
        candidates = null;
      }
      const sr = el.shadowRoot;
      if (!sr) {
        if (definedTags.has(tag)) watch(el, tag);
        else if (!undefinedTags.has(tag)) {
          if (el.matches(':defined')) {
            definedTags.add(tag);
            watch(el, tag);
          } else undefinedTags.set(tag, el);
        }
        return false;
      }
      if (hosts.has(el)) return false;
      hosts.add(el);
      unwatch(el);
      lightTags.delete(tag);
      young.push(el);
      newFields(sr); // counted as seen; a new host means a rescan anyway
      return true;
    }

    /** A defined custom element without a shadow root: checked again on the next looks (see checkWatched) */
    function watch(el, tag) {
      if (watched.size >= MAX_WATCH || lightTags.has(tag) || watched.has(el)) return;
      if ((perTag.get(tag) || 0) >= MAX_WATCH_PER_TAG) return;
      perTag.set(tag, (perTag.get(tag) || 0) + 1);
      watched.set(el, { tag, until: now() + WATCH_MS });
    }

    function unwatch(el) {
      const w = watched.get(el);
      if (!w) return;
      watched.delete(el);
      const n = (perTag.get(w.tag) || 1) - 1;
      if (n > 0) perTag.set(w.tag, n);
      else perTag.delete(w.tag);
    }

    /** Watched elements that attached a shadow root since become hosts; elements gone or out of time are dropped */
    function checkWatched() {
      let found = false;
      const t = now();
      for (const [el, w] of watched) {
        if (!el.isConnected) unwatch(el);
        else if (el.shadowRoot) {
          unwatch(el);
          if (checkCustom(el, w.tag)) found = true;
        } else if (t >= w.until) {
          unwatch(el);
          if (lightTags.size < MAX_TAGS) lightTags.add(w.tag);
        }
      }
      return found;
    }

    /** Walk and observe the new hosts still in the page; true if their shadow trees brought something new */
    function settle() {
      let found = false;
      const list = young;
      young = [];
      for (const h of list) {
        const sr = h.isConnected && hosts.has(h) ? h.shadowRoot : null;
        if (!sr) continue;
        onRoot(sr);
        if (inspectTree(sr, true)) found = true;
      }
      return found;
    }

    /** One element (`tag`: its localName, already lowercase for HTML and custom elements) */
    function check(el, tag, onlyNew) {
      if (FIELD_TAGS.has(tag)) {
        if (onlyNew && seenFields.has(el)) return false;
        seenFields.add(el);
        return true;
      }
      return tag.includes('-') && !OWN_TAGS.has(tag) && checkCustom(el, tag);
    }

    /** `node` (element or shadow root) and everything below it; true when a rescan is needed */
    function inspectTree(node, onlyNew = false) {
      let found = false;
      if (node.nodeType === ELEMENT_NODE) {
        const tag = node.localName;
        if (OWN_TAGS.has(tag)) return false;
        found = check(node, tag, onlyNew);
      }
      // Tree order along the element links: no list per node, no selector matching (both cost more)
      let n = node.firstElementChild;
      while (n) {
        if (check(n, n.localName, onlyNew)) found = true;
        const child = n.firstElementChild;
        if (child) {
          n = child;
          continue;
        }
        let next = n.nextElementSibling;
        while (!next) {
          n = n.parentNode; // not parentElement: the top elements of a shadow root have none
          if (!n || n === node) return found;
          next = n.nextElementSibling;
        }
        n = next;
      }
      return found;
    }

    /** Inputs and iframes in `rootNode` (the page or a shadow root) not seen before; all are seen now */
    function newFields(rootNode) {
      let found = false;
      if (!rootNode.querySelector('input, iframe')) return false; // most shadow roots: no list at all
      const list = rootNode.querySelectorAll('input, iframe');
      for (let i = 0; i < list.length; i++) {
        if (seenFields.has(list[i])) continue;
        seenFields.add(list[i]);
        found = true;
      }
      return found;
    }

    /** Tags that were not defined yet: did the page define them since? Then check their elements again */
    function checkUpgrades() {
      let found = false;
      const first = (tag) => doc().querySelector(tag) || roots().reduce((hit, sr) => hit || sr.querySelector(tag), null);
      for (const [tag, sample] of undefinedTags) {
        const el = sample.isConnected ? sample : first(tag);
        if (!el) {
          undefinedTags.delete(tag); // none left; a new one is noted again when it is added
          continue;
        }
        undefinedTags.set(tag, el);
        if (!el.matches(':defined')) continue;
        undefinedTags.delete(tag);
        definedTags.add(tag);
        for (const r of [doc(), ...roots()]) for (const e of r.querySelectorAll(tag)) if (checkCustom(e, tag)) found = true;
      }
      return found;
    }

    /**
     * Busy page (light DOM; changes inside known shadow roots are still queued): the browser finds the possible
     * hosts, so JavaScript does not touch every element; `everything` (or too many tag names): walk them all.
     */
    function walkAll(everything) {
      const d = doc();
      let found = newFields(d);
      if (!candidates && customTags.size < MAX_TAGS) candidates = [':not(:defined)', ...[...customTags].map(escape)].join(',');
      const hostFound = (n) => n.shadowRoot && !hosts.has(n) && isCustomElement(n) && checkCustom(n, tagOf(n));
      if (candidates && !everything) {
        const list = d.querySelectorAll(candidates);
        for (let i = 0; i < list.length; i++) if (hostFound(list[i])) found = true;
        return found;
      }
      const walker = d.createTreeWalker(d.documentElement, 1); // NodeFilter.SHOW_ELEMENT
      for (let n = walker.nextNode(); n; n = walker.nextNode()) if (hostFound(n)) found = true; // one shadowRoot call each
      return found;
    }

    /**
     * The page at start: the same answers as inspectTree(page), but the browser finds the inputs, iframes and
     * custom elements of the light DOM (one query, one XPath), so JavaScript touches only those, not every
     * element. Small pages and frames hold few or none of them. Null where XPath is missing or fails (the
     * caller walks the page then).
     */
    function inspectPage(d) {
      if (typeof d.evaluate !== 'function') return null;
      let list;
      try {
        // 7 = XPathResult.ORDERED_NODE_SNAPSHOT_TYPE: tree order, as the walk finds them
        list = d.evaluate(CUSTOM_XPATH, d, null, 7, null);
      } catch {
        return null;
      }
      let found = newFields(d);
      for (let i = 0; i < list.snapshotLength; i++) {
        const el = list.snapshotItem(i);
        const tag = el.localName;
        if (!OWN_TAGS.has(tag) && checkCustom(el, tag)) found = true;
      }
      return found;
    }

    /** Known open shadow roots of hosts still in the page (hosts that left are forgotten) */
    function roots() {
      const out = [];
      for (const h of hosts) {
        const sr = h.isConnected ? h.shadowRoot : null;
        if (sr) out.push(sr);
        else hosts.delete(h);
      }
      return out;
    }

    /**
     * Observer callback part: queue added elements, note input attribute changes; no walking.
     * @param {boolean} [inShadow] records from inside known shadow roots (always queued)
     * @returns {boolean} a look() is due
     */
    function note(mutations, inShadow = false) {
      let added = false;
      for (const m of mutations || []) {
        if (!m) continue;
        if (m.type === 'childList') {
          if (fullPass && !inShadow) {
            added = true; // the walk at the tick covers it
            continue;
          }
          const nodes = m.addedNodes || [];
          for (let i = 0; i < nodes.length; i++) if (nodes[i] && nodes[i].nodeType === ELEMENT_NODE) queued.push(nodes[i]);
          if (queued.length > BUSY_ROOTS) fullPass = added = true; // what is queued is still looked at
        } else if (m.type === 'attributes' && !attrChanged && fieldAttributeChange(m)) attrChanged = true;
      }
      return added || queued.length > 0 || attrChanged;
    }

    /** @returns {boolean} a rescan is needed */
    function look() {
      let need = attrChanged;
      attrChanged = false;
      if (young.length && settle()) need = true;
      // Tags noted in earlier looks first: the ones found below were not defined a moment ago
      if (undefinedTags.size && checkUpgrades()) need = true;
      if (watched.size && checkWatched()) need = true;
      if (fullPass) {
        if (walkAll(busyTicks === 1)) need = true;
        busyTicks = busyTicks > 0 ? busyTicks - 1 : BUSY_TICKS;
        fullPass = busyTicks > 0;
      }
      const nodes = queued;
      queued = [];
      for (const node of nodes) if (node.isConnected && inspectTree(node)) need = true;
      // A few new components (and the ones inside them): settled now, so nested ones are found in this look
      for (let i = 0; i < 4 && young.length && young.length <= SETTLE_NOW; i++) if (settle()) need = true;
      return need;
    }

    return {
      note,
      look,
      roots,
      /**
       * New shadow roots wait for the next look, and watched elements may still attach one: content.js
       * schedules a look even on a quiet page while this is true (at most WATCH_MS after the last watched one)
       */
      settling: () => young.length > 0 || watched.size > 0,
      /**
       * A custom element known to have an open shadow root (the focused host): tracked from now on, its shadow
       * tree walked and observed at once. True if it is a new host.
       */
      adopt(el) {
        if (!el || !el.shadowRoot || !isCustomElement(el) || hosts.has(el)) return false;
        const added = checkCustom(el, tagOf(el));
        while (young.length) settle();
        return added;
      },
      /** The page at start: its shadow roots (at any depth) are walked and observed at once (see inspectPage) */
      inspect(node) {
        const d = opts.document || (typeof document !== 'undefined' ? document : null);
        const page = d && node === d.documentElement ? inspectPage(d) : null;
        const found = page === null ? inspectTree(node) : page;
        while (young.length) settle();
        return found;
      },
      stats: () => ({ busy: fullPass, hosts: hosts.size, undefinedTags: undefinedTags.size, queued: queued.length, watched: watched.size }),
    };
  }

  /**
   * Throttle: `fn` runs at most once per `intervalMs`, a little after the first request (`delayMs`) so a burst
   * of mutations is handled in one go. Requests while a run is scheduled are merged into it.
   * @param {Function} fn
   * @param {{intervalMs?:number, delayMs?:number, now?:()=>number, setTimeout?:Function}} [opts]
   */
  function createThrottle(fn, opts = {}) {
    const intervalMs = opts.intervalMs ?? 1000;
    const delayMs = opts.delayMs ?? 100;
    const now = opts.now || (() => Date.now());
    const later = opts.setTimeout || ((f, ms) => setTimeout(f, ms));
    let lastRun = -Infinity;
    let pending = false;
    function request() {
      if (pending) return;
      pending = true;
      const wait = Math.max(delayMs, lastRun + intervalMs - now());
      later(() => {
        pending = false;
        lastRun = now();
        fn();
      }, wait);
    }
    /** A run is scheduled: further requests until it runs change nothing */
    request.pending = () => pending;
    return request;
  }

  const api = { createShadowTracker, isCustomElement, createThrottle, FIELD_ATTRIBUTES };
  root.CAScan = api;
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
})(typeof self !== 'undefined' ? self : globalThis);
