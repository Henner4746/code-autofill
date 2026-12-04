'use strict';

// When the content script looks for code fields again. Pure decisions over MutationRecords, so the
// observer does not rescan the whole page for every class or style change of a busy page. Loaded
// before content.js through the manifest; also runs under Node (tests). Sets self.CAScan.

(function (root) {
  const ELEMENT_NODE = 1;
  const OWN_TAGS = new Set(['code-autofill-bar']); // our own suggestion bar never triggers a rescan
  const FIELD_TAGS = new Set(['input', 'iframe']);
  // Attribute changes that can turn an input into a code field (class and style are deliberately not here)
  const FIELD_ATTRIBUTES = new Set(['type', 'autocomplete', 'hidden']);
  const MAX_WALK = 5000; // beyond this many added nodes, rescan instead of walking on

  function tagOf(node) {
    return node && typeof node.localName === 'string' ? node.localName.toLowerCase() : '';
  }

  /** Custom elements always carry a hyphen in their tag name ("my-otp-input") */
  function isCustomElement(node) {
    const tag = tagOf(node);
    return tag.includes('-') && !OWN_TAGS.has(tag);
  }

  function* descendants(node) {
    if (typeof node.getElementsByTagName === 'function') {
      yield* node.getElementsByTagName('*');
      return;
    }
    const stack = [...(node.children || [])].reverse();
    while (stack.length) {
      const n = stack.pop();
      yield n;
      if (n.children) for (let i = n.children.length - 1; i >= 0; i--) stack.push(n.children[i]);
    }
  }

  /** Marks `out` for one element tag; true once both kinds were found (nothing more to learn) */
  function inspectTag(tag, out) {
    if (FIELD_TAGS.has(tag)) out.field = true;
    else if (tag.includes('-') && !OWN_TAGS.has(tag)) out.custom = true;
    return out.field && out.custom;
  }

  /** What an added node brings: an input or iframe (field), a custom element (custom), or nothing */
  function inspectNode(node, out) {
    if (!node || node.nodeType !== ELEMENT_NODE) return;
    const own = tagOf(node);
    if (OWN_TAGS.has(own) || inspectTag(own, out)) return;
    if (node.firstElementChild !== undefined) {
      // Browser: tree-order walk along element links, no generator and no NodeList per added node
      let n = node.firstElementChild;
      let seen = 1;
      while (n) {
        if (++seen > MAX_WALK) {
          out.field = true;
          return;
        }
        if (inspectTag(tagOf(n), out)) return;
        if (n.firstElementChild) n = n.firstElementChild;
        else {
          while (n !== node && !n.nextElementSibling) n = n.parentElement;
          n = n === node ? null : n.nextElementSibling;
        }
      }
      return;
    }
    let seen = 1;
    for (const n of descendants(node)) {
      if (++seen > MAX_WALK) {
        out.field = true;
        return;
      }
      if (inspectTag(tagOf(n), out)) return;
    }
  }

  function containsInput(node) {
    if (!node || node.nodeType !== ELEMENT_NODE) return false;
    if (tagOf(node) === 'input') return true;
    if (typeof node.querySelector === 'function') return !!node.querySelector('input');
    for (const n of descendants(node)) if (tagOf(n) === 'input') return true;
    return false;
  }

  /**
   * Looks at a batch of MutationRecords.
   * @returns {{rescan:boolean, custom:boolean}} rescan: new inputs, iframes or custom elements appeared, or an
   *   input's type/autocomplete/hidden changed; custom: the batch added custom elements (shadow roots possible)
   */
  function classifyMutations(mutations) {
    const out = { field: false, custom: false };
    let attr = false;
    for (const m of mutations || []) {
      if (!m) continue;
      if (m.type === 'childList') {
        const nodes = m.addedNodes || [];
        for (let i = 0; i < nodes.length; i++) {
          inspectNode(nodes[i], out);
          if (out.field && out.custom) break;
        }
      } else if (m.type === 'attributes' && !attr && FIELD_ATTRIBUTES.has(m.attributeName)) {
        // "hidden" may reveal a whole step with a code field inside, the others only matter on inputs
        attr = m.attributeName === 'hidden' ? containsInput(m.target) : tagOf(m.target) === 'input';
      }
    }
    return { rescan: out.field || out.custom || attr, custom: out.custom };
  }

  /** Should this batch of mutations cause a rescan? Class or style changes alone never do. */
  function shouldRescan(mutations) {
    return classifyMutations(mutations).rescan;
  }

  /** Does the page contain custom elements (the only place where open shadow roots with inputs usually live)? */
  function hasCustomElements(rootNode) {
    if (!rootNode) return false;
    if (typeof rootNode.getElementsByTagName === 'function') {
      const all = rootNode.getElementsByTagName('*');
      for (let i = 0; i < all.length; i++) if (isCustomElement(all[i])) return true;
      return false;
    }
    for (const n of descendants(rootNode)) if (isCustomElement(n)) return true;
    return false;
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

  const api = { shouldRescan, classifyMutations, hasCustomElements, isCustomElement, createThrottle, FIELD_ATTRIBUTES };
  root.CAScan = api;
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
})(typeof self !== 'undefined' ? self : globalThis);
