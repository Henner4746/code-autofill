'use strict';

// Tests for lib/scan.js: the content script rescans for code fields only when the page added inputs,
// iframes or custom elements with an open shadow root, at most once per second, and looks into the shadow
// roots it already knows instead of walking every element. Uses small fake nodes, no browser or DOM library.

const test = require('node:test');
const assert = require('node:assert/strict');

const S = require('../lib/scan.js');

// Every read of an element's tag name, to check that subtrees are walked once and not again
const reads = { n: 0 };

/** The selectors lib/scan.js uses: a tag, ':not(:defined)', or a list of those ('input, iframe'); '*' */
function selMatches(node, sel) {
  return sel === '*' || sel.split(',').some((t) => (t.trim() === ':not(:defined)' ? node.defined === false : t.trim() === node._tag));
}

/** Elements below a list of children, in tree order, matching `sel` */
function all(children, sel) {
  const out = [];
  const walk = (list) => {
    for (const c of list) {
      if (selMatches(c, sel)) out.push(c);
      walk(c.children || []);
    }
  };
  walk(children);
  return out;
}

/**
 * Element links and native queries of a fake parent (element or shadow root), computed from `children` so
 * a test can push children later
 */
function parentLinks(node) {
  Object.defineProperty(node, 'firstElementChild', {
    get() {
      for (const c of node.children) c.parentNode = node;
      return node.children[0] || null;
    },
  });
  node.querySelector = (sel) => all(node.children, sel)[0] || null;
  node.querySelectorAll = (sel) => all(node.children, sel);
  return node;
}

/** Fake element: el('div', el('input')); custom tags are defined unless undef() says otherwise */
function el(tag, ...children) {
  const node = parentLinks({
    nodeType: 1,
    _tag: tag, // for the fake selector matching (reads of localName are counted)
    children,
    parentNode: null,
    isConnected: true,
    shadowRoot: null,
    defined: true,
    matchesCalls: 0,
    matches(sel) {
      assert.equal(sel, ':defined');
      this.matchesCalls++;
      return this.defined;
    },
  });
  Object.defineProperty(node, 'nextElementSibling', {
    get() {
      const p = node.parentNode;
      return p ? p.children[p.children.indexOf(node) + 1] || null : null;
    },
  });
  Object.defineProperty(node, 'localName', {
    configurable: true,
    get() {
      reads.n++;
      return tag;
    },
  });
  return node;
}
const text = () => ({ nodeType: 3, localName: undefined });

/** Fake open shadow root */
const shadow = (...children) => parentLinks({ nodeType: 11, children });
/** Give `node` an open shadow root holding `children` */
function host(node, ...children) {
  node.shadowRoot = shadow(...children);
  return node;
}
function undef(node) {
  node.defined = false;
  return node;
}
/** Fake document for the lookups by tag name (elements of a tag that got defined) */
const doc = (...children) => parentLinks({ nodeType: 9, children });

const added = (...nodes) => ({ type: 'childList', addedNodes: nodes, removedNodes: [] });
const removed = (...nodes) => ({ type: 'childList', addedNodes: [], removedNodes: nodes });
const attr = (target, attributeName) => ({ type: 'attributes', target, attributeName });

/** One observer batch, then the throttled look: does it rescan? */
function rescans(mutations, tracker = S.createShadowTracker()) {
  tracker.note(mutations);
  return tracker.look();
}

test('an added input causes a rescan', () => {
  assert.equal(rescans([added(el('input'))]), true);
});

test('an input deep inside an added subtree causes a rescan', () => {
  assert.equal(rescans([added(el('div', el('section', el('form', el('label', el('input'))))))]), true);
});

test('an added iframe causes a rescan', () => {
  assert.equal(rescans([added(el('div', el('iframe')))]), true);
});

test('custom elements cause a rescan only when they have an open shadow root', () => {
  assert.equal(rescans([added(el('my-otp-input'))]), false);
  assert.equal(rescans([added(el('div', el('span', el('x-code-box'))))]), false);
  const roots = [];
  const t = S.createShadowTracker({ onRoot: (r) => roots.push(r) });
  const box = host(el('x-code-box'), el('input'));
  assert.equal(rescans([added(el('div', el('span', box)))], t), true);
  assert.deepEqual(t.roots(), [box.shadowRoot]);
  assert.deepEqual(roots, [box.shadowRoot]); // observed from now on
  assert.equal(t.settling(), false);
});

test('a component inside a new shadow root is found in the same look', () => {
  const t = S.createShadowTracker();
  const inner = host(el('otp-boxes'), el('input'));
  const outer = host(el('login-form'), el('div', inner));
  assert.equal(rescans([added(outer)], t), true);
  assert.deepEqual(t.roots(), [outer.shadowRoot, inner.shadowRoot]);
});

/** Many components at once (more than the tracker settles right away), with a span in each shadow root */
const cards = (n, tag = 'x-card') => Array.from({ length: n }, () => host(el(tag), el('span')));

test('many new components at once: walked and observed at the next look, if they are still there', () => {
  const roots = [];
  const t = S.createShadowTracker({ onRoot: (r) => roots.push(r) });
  const batch = cards(60);
  assert.equal(rescans([added(...batch)], t), true);
  assert.equal(t.roots().length, 60); // known (and looked into for inputs) right away
  assert.deepEqual(roots, []);
  assert.equal(t.settling(), true); // content.js schedules that next look even if the page stays quiet
  // Most leave before the next look (a page replacing its content); the rest are observed then
  for (const c of batch.slice(10)) c.isConnected = false;
  batch[0].shadowRoot.children.push(el('input')); // rendered its code step before it was observed
  batch[1].shadowRoot.children.push(host(el('otp-boxes'), el('p'))); // a component inside
  assert.equal(t.look(), true);
  assert.equal(roots.length, 11);
  assert.deepEqual(roots.slice(0, 10), batch.slice(0, 10).map((c) => c.shadowRoot));
  assert.equal(t.roots().length, 11);
  assert.equal(t.settling(), false);
  assert.equal(t.look(), false);
});

test('added nodes without inputs, iframes or shadow roots do not rescan', () => {
  assert.equal(rescans([added(el('div', el('p'), el('span', el('img')))), added(text())]), false);
  assert.equal(rescans([added(el('button'), el('select'), el('textarea'))]), false);
});

test('class or style changes alone never cause a rescan, not even on inputs', () => {
  const input = el('input');
  const t = S.createShadowTracker();
  assert.equal(t.note([attr(input, 'class'), attr(input, 'style'), attr(el('div', input), 'class'), attr(el('div', input), 'style')]), false);
  assert.equal(t.look(), false);
});

test('removed nodes alone never cause a rescan', () => {
  const t = S.createShadowTracker();
  assert.equal(t.note([removed(el('input')), removed(el('iframe'))]), false);
  assert.equal(t.look(), false);
});

test('an input changing its type or autocomplete causes a rescan, other elements do not', () => {
  assert.equal(rescans([attr(el('input'), 'type')]), true);
  assert.equal(rescans([attr(el('input'), 'autocomplete')]), true);
  assert.equal(rescans([attr(el('div'), 'type')]), false);
});

test('"hidden" toggled on a container counts only when it holds an input', () => {
  assert.equal(rescans([attr(el('div', el('form', el('input'))), 'hidden')]), true);
  assert.equal(rescans([attr(el('div', el('p')), 'hidden')]), false);
});

test('our own suggestion bar never causes a rescan', () => {
  assert.equal(rescans([added(el('code-autofill-bar', el('input')))]), false);
  const t = S.createShadowTracker();
  assert.equal(rescans([added(host(el('code-autofill-bar'), el('input')))], t), false);
  assert.deepEqual(t.roots(), []);
});

test('empty or missing batches do not rescan', () => {
  const t = S.createShadowTracker();
  assert.equal(t.note([]), false);
  assert.equal(t.note(undefined), false);
  assert.equal(t.note([null, added()]), false);
  assert.equal(t.look(), false);
});

test('inspect: the page at start, shadow roots found at any depth (our own bar does not count)', () => {
  const roots = [];
  const t = S.createShadowTracker({ onRoot: (r) => roots.push(r) });
  assert.equal(t.inspect(el('html', el('body', el('div', el('p'))))), false);
  assert.equal(t.inspect(el('html', el('body', host(el('code-autofill-bar'), el('input'))))), false);
  const inner = host(el('otp-boxes'), el('input'));
  const outer = host(el('login-form'), el('div', inner));
  assert.equal(t.inspect(el('html', el('body', el('main', outer)))), true);
  assert.deepEqual(roots, [outer.shadowRoot, inner.shadowRoot]); // nested: found inside the outer shadow root
  assert.deepEqual(t.roots(), [outer.shadowRoot, inner.shadowRoot]);
});

test('added subtrees are walked once: a later look walks only what was added since', () => {
  const t = S.createShadowTracker();
  const big = el('div', ...Array.from({ length: 500 }, (_, i) => el(i % 2 ? 'x-row' : 'p', el('span'))));
  t.note([added(big)]);
  assert.equal(t.look(), false);
  reads.n = 0;
  assert.equal(t.look(), false); // nothing new: nothing walked
  assert.equal(reads.n, 0);
  t.note([added(el('li'))]);
  t.look();
  assert.equal(reads.n, 1); // only the new element
});

test('a large added subtree is walked to the end: a shadow root at its bottom is found', () => {
  const deep = host(el('x-late'), el('input'));
  const big = el('div', ...Array.from({ length: 6000 }, () => el('p')), deep);
  const t = S.createShadowTracker();
  assert.equal(rescans([added(big)], t), true);
  assert.deepEqual(t.roots(), [deep.shadowRoot]);
});

test('nodes that left the page before the look are not walked', () => {
  const gone = el('div', el('input'), host(el('x-box'), el('input')));
  gone.isConnected = false;
  const t = S.createShadowTracker();
  assert.equal(rescans([added(gone)], t), false);
  assert.deepEqual(t.roots(), []);
});

test('hosts that left the page are forgotten', () => {
  const t = S.createShadowTracker();
  const a = host(el('x-a'), el('input'));
  const b = host(el('x-b'), el('input'));
  t.note([added(a, b)]);
  t.look();
  assert.deepEqual(t.roots(), [a.shadowRoot, b.shadowRoot]);
  a.isConnected = false;
  assert.deepEqual(t.roots(), [b.shadowRoot]);
  assert.equal(t.stats().hosts, 1);
  // Back in the page: found again when it is added again
  a.isConnected = true;
  t.note([added(a)]);
  assert.equal(t.look(), true);
  assert.deepEqual(t.roots(), [b.shadowRoot, a.shadowRoot]);
});

test('a known host added again is no reason to rescan', () => {
  const t = S.createShadowTracker();
  const a = host(el('x-a'), el('p'));
  assert.equal(rescans([added(a)], t), true);
  assert.equal(rescans([added(el('div', a))], t), false);
});

test('a custom element defined later: its shadow root is found at the next look', () => {
  const late = undef(el('sl-input'));
  const document = doc(el('body', late));
  const roots = [];
  const t = S.createShadowTracker({ document, onRoot: (r) => roots.push(r) });
  assert.equal(rescans([added(late)], t), false); // not defined yet, no shadow root
  assert.equal(t.stats().undefinedTags, 1);
  assert.equal(t.look(), false); // still not defined: nothing
  // The page defines it: upgraded in place, without any mutation the observer would see
  late.defined = true;
  host(late, el('input'));
  assert.equal(t.look(), true);
  assert.deepEqual(t.roots(), [late.shadowRoot]);
  assert.equal(t.stats().undefinedTags, 0);
  t.look();
  assert.deepEqual(roots, [late.shadowRoot]);
});

test('undefined tags: a removed sample is replaced from the page, or the tag is dropped', () => {
  const first = undef(el('app-row'));
  const second = undef(el('app-row'));
  const body = el('body', second);
  const t = S.createShadowTracker({ document: doc(body) });
  t.note([added(first)]);
  t.look();
  first.isConnected = false;
  assert.equal(t.look(), false);
  assert.equal(t.stats().undefinedTags, 1); // second one stands in
  // The second one gets defined with a shadow root: found through the replacement
  second.defined = true;
  host(second, el('input'));
  assert.equal(t.look(), true);
  assert.deepEqual(t.roots(), [second.shadowRoot]);

  const lone = undef(el('ng-thing'));
  const t2 = S.createShadowTracker({ document: doc(el('body')) });
  t2.note([added(lone)]);
  t2.look();
  lone.isConnected = false;
  t2.look();
  assert.equal(t2.stats().undefinedTags, 0);
});

test('defined custom elements without a shadow root are asked ":defined" once per tag', () => {
  const rows = Array.from({ length: 50 }, () => el('x-row', el('span')));
  const t = S.createShadowTracker();
  assert.equal(rescans([added(...rows)], t), false);
  assert.equal(rows.reduce((a, r) => a + r.matchesCalls, 0), 1);
  const more = Array.from({ length: 50 }, () => undef(el('y-row')));
  assert.equal(rescans([added(...more)], t), false);
  assert.equal(more.reduce((a, r) => a + r.matchesCalls, 0), 1);
});

test('the observer part only queues: no walking until the look', () => {
  const t = S.createShadowTracker();
  const sub = el('div', el('p', el('span')), el('input'));
  reads.n = 0;
  assert.equal(t.note([added(sub, text())]), true);
  assert.equal(reads.n, 0);
  assert.equal(t.stats().queued, 1);
  assert.equal(t.look(), true);
  assert.equal(t.stats().queued, 0);
});

/** Fake page for the walks over a busy page: documentElement, queries, createTreeWalker */
function page(...children) {
  const html = el('html', ...children);
  return {
    documentElement: html,
    querySelector: (sel) => all([html], sel)[0] || null,
    querySelectorAll: (sel) => all([html], sel),
    createTreeWalker(root) {
      const list = all(root.children, '*');
      let i = 0;
      return { nextNode: () => list[i++] || null };
    },
  };
}

test('a busy page (over 1000 added subtrees in a tick): the browser finds the candidates, no queue', () => {
  const body = el('body', el('input'));
  const document = page(body);
  const roots = [];
  const t = S.createShadowTracker({ document, onRoot: (r) => roots.push(r) });
  t.inspect(document.documentElement);
  const rows = () => Array.from({ length: 300 }, () => el('x-row', el('span')));
  for (let i = 0; i < 4; i++) t.note([added(...rows())]); // 1,200 rows within one tick
  assert.equal(t.stats().busy, true);
  assert.equal(t.stats().queued, 1200); // looked at once more (tag names are learned), then nothing is queued
  assert.equal(t.look(), false); // the input was there before: no rescan
  assert.equal(t.stats().queued, 0);
  // While busy, added rows are not even looked at by the observer part
  reads.n = 0;
  assert.equal(t.note([added(...rows())]), true);
  assert.equal(reads.n, 0);
  assert.equal(t.look(), false);
  // Something that matters still turns up: a component of a known tag with a shadow root, a new input
  const card = host(el('x-row'), el('input'));
  body.children.push(card);
  t.note([added(card)]);
  assert.equal(t.look(), true);
  assert.deepEqual(t.roots(), [card.shadowRoot]);
  assert.deepEqual(roots, [card.shadowRoot]); // a single new component: observed right away
  // Changes inside a known shadow root come through its own observer, also while busy
  const inner = el('div', el('input'));
  card.shadowRoot.children.push(inner);
  t.note([added(inner)], true);
  assert.equal(t.stats().queued, 1);
  assert.equal(t.look(), true);
  body.children.push(el('div', el('input')));
  t.note([added(el('p'))]);
  assert.equal(t.look(), true);
  // An attribute change on an input still counts
  t.note([attr(el('input'), 'autocomplete')]);
  assert.equal(t.look(), true);
  // After a few ticks it looks at added subtrees again
  for (let i = 0; i < 2; i++) {
    t.note([added(el('p'))]);
    t.look();
  }
  assert.equal(t.stats().busy, false);
  t.note([added(el('li'))]);
  assert.equal(t.stats().queued, 1);
});

test('inspect of the page with XPath: the same hosts in the same order, without touching every element', () => {
  const make = () => {
    const inner = host(el('otp-boxes'), el('input'));
    const outer = host(el('login-form'), el('div', inner));
    const later = undef(el('x-later', el('span')));
    const filler = Array.from({ length: 50 }, () => el('div', el('span'), el('b')));
    return { outer, inner, later, document: page(el('body', ...filler, el('main', outer), el('input'), later, host(el('code-autofill-bar'), el('input')))) };
  };
  // The walk (no XPath, as in these tests so far) ...
  const a = make();
  const rootsA = [];
  const ta = S.createShadowTracker({ document: a.document, onRoot: (r) => rootsA.push(r) });
  assert.equal(ta.inspect(a.document.documentElement), true);
  // ... and the browser's XPath: elements whose tag holds a hyphen, light DOM only, in tree order
  const b = make();
  const queries = [];
  b.document.evaluate = (expr, ctx, ns, type) => {
    queries.push([expr, type]);
    const hits = all([b.document.documentElement], '*').filter((n) => n._tag.includes('-'));
    return { snapshotLength: hits.length, snapshotItem: (i) => hits[i] };
  };
  const rootsB = [];
  const tb = S.createShadowTracker({ document: b.document, onRoot: (r) => rootsB.push(r) });
  reads.n = 0;
  assert.equal(tb.inspect(b.document.documentElement), true);
  assert.ok(reads.n < 20, `only the custom elements and the shadow trees are read (${reads.n})`);
  assert.deepEqual(queries, [["//*[contains(local-name(), '-')]", 7]]);
  assert.deepEqual(rootsB, [b.outer.shadowRoot, b.inner.shadowRoot]);
  assert.deepEqual(tb.roots(), [b.outer.shadowRoot, b.inner.shadowRoot]);
  assert.deepEqual(rootsA.length, rootsB.length);
  assert.deepEqual(tb.stats(), ta.stats());
  // The page's input was counted as seen: the busy pass that asks for new fields finds none
  for (const t of [ta, tb]) {
    t.note([added(...Array.from({ length: 1001 }, () => el('p')))]);
    assert.equal(t.look(), false);
  }
  // A subtree other than the page is still walked
  const c = host(el('x-card'), el('input'));
  assert.equal(tb.inspect(el('div', c)), true);
  assert.equal(queries.length, 1);
});

test('busy page: an undefined component is found at once, one of a tag new to the page by the end of the spell', () => {
  const body = el('body');
  const document = page(body);
  const t = S.createShadowTracker({ document });
  t.inspect(document.documentElement);
  const busy = () => {
    for (let i = 0; i < 4; i++) t.note([added(...Array.from({ length: 300 }, () => el('div', el('span'))))]);
  };
  busy();
  t.look();
  // Not defined (as Angular components): the browser's ':not(:defined)' finds it
  const ng = undef(host(el('app-otp'), el('input')));
  body.children.push(ng);
  t.note([added(ng)]);
  assert.equal(t.look(), true);
  assert.deepEqual(t.roots(), [ng.shadowRoot]);
  // A defined component of a tag never seen: found by the walk over every element at the end of the spell
  const card = host(el('x-new-card'), el('input'));
  body.children.push(card);
  let ticks = 0;
  while (!t.roots().includes(card.shadowRoot) && ticks < 10) {
    t.note([added(el('p'))]);
    t.look();
    ticks++;
  }
  assert.ok(t.roots().includes(card.shadowRoot));
  assert.ok(ticks <= 5, `found after ${ticks} ticks`);
  assert.equal(t.stats().busy, false);
});

test('throttle: a burst of requests runs once, at most once per second', () => {
  let now = 0;
  const timers = [];
  const runs = [];
  const request = S.createThrottle(() => runs.push(now), {
    intervalMs: 1000,
    delayMs: 100,
    now: () => now,
    setTimeout: (fn, ms) => timers.push({ at: now + ms, fn }),
  });
  const advance = (to) => {
    for (;;) {
      timers.sort((a, b) => a.at - b.at);
      if (!timers.length || timers[0].at > to) break;
      const t = timers.shift();
      now = t.at;
      t.fn();
    }
    now = to;
  };

  for (let i = 0; i < 50; i++) request(); // 50 mutations in one tick
  advance(99);
  assert.deepEqual(runs, []);
  advance(100);
  assert.deepEqual(runs, [100]); // one run, shortly after the first request

  now = 300;
  request();
  request();
  advance(5000);
  assert.deepEqual(runs, [100, 1100]); // the next run waits until a second has passed

  now = 9000;
  request();
  advance(9100);
  assert.deepEqual(runs, [100, 1100, 9100]); // after a quiet second it runs again after the short delay

  // Never two runs closer than a second, whatever the request pattern
  for (let t = 9100; t < 20000; t += 37) {
    advance(t);
    request();
  }
  advance(25000);
  for (let i = 1; i < runs.length; i++) assert.ok(runs[i] - runs[i - 1] >= 1000, `${runs[i - 1]} -> ${runs[i]}`);
});

test('throttle: pending() is true from a request until the run', () => {
  let runs = 0;
  const timers = [];
  const request = S.createThrottle(() => runs++, { now: () => 0, setTimeout: (f) => timers.push(f) });
  assert.equal(request.pending(), false);
  request();
  assert.equal(request.pending(), true);
  request();
  assert.equal(timers.length, 1);
  timers.shift()();
  assert.equal(runs, 1);
  assert.equal(request.pending(), false);
});

test('walk: deep and wide subtrees, the same answers', () => {
  assert.equal(rescans([added(el('div', el('section', el('input'))))]), true);
  assert.equal(rescans([added(el('div', el('span', el('x-code-box'))))]), false);
  assert.equal(rescans([added(el('div', el('span', host(el('x-code-box')))))]), true);
  assert.equal(rescans([added(el('div', el('p'), el('span')))]), false);
  assert.equal(rescans([added(el('my-otp', el('input')))]), true);
  assert.equal(rescans([added(el('code-autofill-bar', el('input')))]), false);
  // deep and wide
  const deep = el('div', el('ul', el('li', el('span'))), el('ol', el('li')), el('p', el('b', host(el('x-late')))));
  const t = S.createShadowTracker();
  assert.equal(rescans([added(deep)], t), true);
  assert.equal(t.roots().length, 1);
  assert.equal(rescans([added(el('div', el('ul', el('li')), el('p', el('iframe'))))]), true);
});

test('walk: every element once, in tree order, also inside shadow roots', () => {
  const order = [];
  const watch = (root) => {
    for (const n of all([root], '*')) {
      const tag = n._tag;
      Object.defineProperty(n, 'localName', { get: () => (order.push(tag), tag) });
    }
    return root;
  };
  const tree = watch(el('div', el('a', el('b', el('c')), el('d')), el('e'), el('f', el('g'))));
  const t = S.createShadowTracker();
  t.note([added(tree)]);
  t.look();
  assert.deepEqual(order, ['div', 'a', 'b', 'c', 'd', 'e', 'f', 'g']);

  // A new shadow root: walked along its element links too (its top elements' parentNode is the root)
  order.length = 0;
  const card = watch(el('x-card'));
  card.shadowRoot = shadow(watch(el('header', el('h1'))), watch(el('form', el('label', el('input')))), watch(el('footer')));
  t.note([added(card)]);
  assert.equal(t.look(), true);
  assert.deepEqual(order, ['x-card', 'header', 'h1', 'form', 'label', 'input', 'footer']);
  assert.equal(t.look(), false);
});

test('isCustomElement: a hyphen in the tag, our own bar excluded', () => {
  assert.equal(S.isCustomElement(el('my-login-form')), true);
  assert.equal(S.isCustomElement(el('div')), false);
  assert.equal(S.isCustomElement(el('code-autofill-bar')), false);
  assert.equal(S.isCustomElement(null), false);
});

test('a defined custom element that attaches its shadow root later is found within a few seconds', () => {
  let clock = 0;
  const roots = [];
  const late = el('x-late');
  const t = S.createShadowTracker({ now: () => clock, onRoot: (r) => roots.push(r) });
  assert.equal(rescans([added(late)], t), false); // defined, no shadow root yet
  assert.equal(t.stats().watched, 1);
  assert.equal(t.settling(), true); // content.js keeps looking while it is watched
  clock += 600;
  assert.equal(t.look(), false);
  // attachShadow after a timeout: no mutation the observer would see
  host(late, el('input'));
  clock += 1000;
  assert.equal(t.look(), true);
  assert.deepEqual(t.roots(), [late.shadowRoot]);
  assert.deepEqual(roots, [late.shadowRoot]);
  assert.equal(t.stats().watched, 0);
  assert.equal(t.settling(), false);
  // A second element of the same tag is watched too (the tag is known as defined)
  const late2 = el('x-late');
  t.note([added(late2)]);
  t.look();
  host(late2, el('input'));
  assert.equal(t.look(), true);
  assert.deepEqual(t.roots(), [late.shadowRoot, late2.shadowRoot]);
});

test('watched elements: bounded, dropped when gone, and a tag without a shadow root in time is not watched again', () => {
  let clock = 0;
  const t = S.createShadowTracker({ now: () => clock });
  const rows = Array.from({ length: 100 }, () => el('x-row'));
  t.note([added(...rows)]);
  t.look();
  assert.ok(t.stats().watched <= 32 && t.stats().watched > 0);
  const gone = el('x-gone');
  t.note([added(gone)]);
  t.look();
  gone.isConnected = false;
  t.look();
  clock += 10000; // past the watch time: nothing attached a shadow root
  assert.equal(t.look(), false);
  assert.equal(t.stats().watched, 0);
  assert.equal(t.settling(), false);
  // x-row rendered in the light DOM: new ones are not watched any more
  t.note([added(el('x-row'))]);
  t.look();
  assert.equal(t.stats().watched, 0);
  // A light tag whose element does get a shadow root (when added with it) is a host as usual
  const withRoot = host(el('x-row'), el('input'));
  assert.equal(rescans([added(withRoot)], t), true);
});

test('adopt: a focused host not known yet is tracked and its shadow tree observed at once', () => {
  const roots = [];
  const t = S.createShadowTracker({ onRoot: (r) => roots.push(r) });
  const inner = host(el('x-inner'), el('input'));
  const outer = host(el('x-outer'), inner);
  assert.equal(t.adopt(outer), true);
  assert.deepEqual(t.roots(), [outer.shadowRoot, inner.shadowRoot]);
  assert.deepEqual(roots, [outer.shadowRoot, inner.shadowRoot]);
  assert.equal(t.adopt(outer), false);
  assert.equal(t.adopt(el('x-plain')), false);
  assert.equal(t.adopt(host(el('div'), el('input'))), false);
});

test('a list of one light-DOM component cannot take every watch slot from a late-shadow component', () => {
  let clock = 0;
  const t = S.createShadowTracker({ now: () => clock });
  const rows = Array.from({ length: 40 }, () => el('x-row'));
  const otp = el('x-otp');
  t.note([added(el('div', ...rows, otp))]);
  t.look();
  assert.ok(t.stats().watched <= 4, `watched ${t.stats().watched}`);
  clock += 500;
  host(otp, el('input'));
  assert.equal(t.look(), true);
  assert.equal(t.roots().length, 1);
});
