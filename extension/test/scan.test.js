'use strict';

// Tests for lib/scan.js: the content script rescans for code fields only when the page added inputs,
// iframes or custom elements, at most once per second. Uses small fake nodes, no browser or DOM library.

const test = require('node:test');
const assert = require('node:assert/strict');

const S = require('../lib/scan.js');

/** Fake element: el('div', el('input')) */
function el(tag, ...children) {
  return { nodeType: 1, localName: tag, children };
}
const text = () => ({ nodeType: 3, localName: undefined });
const added = (...nodes) => ({ type: 'childList', addedNodes: nodes, removedNodes: [] });
const removed = (...nodes) => ({ type: 'childList', addedNodes: [], removedNodes: nodes });
const attr = (target, attributeName) => ({ type: 'attributes', target, attributeName });

test('an added input causes a rescan', () => {
  assert.equal(S.shouldRescan([added(el('input'))]), true);
});

test('an input deep inside an added subtree causes a rescan', () => {
  assert.equal(S.shouldRescan([added(el('div', el('section', el('form', el('label', el('input'))))))]), true);
});

test('an added iframe causes a rescan', () => {
  assert.equal(S.shouldRescan([added(el('div', el('iframe')))]), true);
});

test('an added custom element causes a rescan and is reported as custom', () => {
  assert.deepEqual(S.classifyMutations([added(el('my-otp-input'))]), { rescan: true, custom: true });
  assert.deepEqual(S.classifyMutations([added(el('div', el('span', el('x-code-box'))))]), { rescan: true, custom: true });
  assert.deepEqual(S.classifyMutations([added(el('input'))]), { rescan: true, custom: false });
});

test('added nodes without inputs, iframes or custom elements do not rescan', () => {
  assert.equal(S.shouldRescan([added(el('div', el('p'), el('span', el('img')))), added(text())]), false);
  assert.equal(S.shouldRescan([added(el('button'), el('select'), el('textarea'))]), false);
});

test('class or style changes alone never cause a rescan, not even on inputs', () => {
  const input = el('input');
  assert.equal(S.shouldRescan([attr(input, 'class'), attr(input, 'style'), attr(el('div', input), 'class'), attr(el('div', input), 'style')]), false);
});

test('removed nodes alone never cause a rescan', () => {
  assert.equal(S.shouldRescan([removed(el('input')), removed(el('iframe'))]), false);
});

test('an input changing its type or autocomplete causes a rescan, other elements do not', () => {
  assert.equal(S.shouldRescan([attr(el('input'), 'type')]), true);
  assert.equal(S.shouldRescan([attr(el('input'), 'autocomplete')]), true);
  assert.equal(S.shouldRescan([attr(el('div'), 'type')]), false);
});

test('"hidden" toggled on a container counts only when it holds an input', () => {
  assert.equal(S.shouldRescan([attr(el('div', el('form', el('input'))), 'hidden')]), true);
  assert.equal(S.shouldRescan([attr(el('div', el('p')), 'hidden')]), false);
});

test('our own suggestion bar never causes a rescan', () => {
  assert.deepEqual(S.classifyMutations([added(el('code-autofill-bar'))]), { rescan: false, custom: false });
});

test('empty or missing batches do not rescan', () => {
  assert.equal(S.shouldRescan([]), false);
  assert.equal(S.shouldRescan(undefined), false);
  assert.equal(S.shouldRescan([null, added()]), false);
});

test('hasCustomElements: only when a tag with a hyphen exists (our own bar does not count)', () => {
  assert.equal(S.hasCustomElements(el('html', el('body', el('div', el('input'))))), false);
  assert.equal(S.hasCustomElements(el('html', el('body', el('code-autofill-bar')))), false);
  assert.equal(S.hasCustomElements(el('html', el('body', el('div', el('my-login-form'))))), true);
  assert.equal(S.hasCustomElements(null), false);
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

test('a large added subtree stops the walk and rescans', () => {
  const big = el('div', ...Array.from({ length: 6000 }, () => el('p')));
  assert.deepEqual(S.classifyMutations([added(big)]), { rescan: true, custom: false });
});

/** Fake element with the browser's element links and getElementsByTagName('*') (the fast paths) */
function domEl(tag, ...children) {
  const node = { nodeType: 1, localName: tag, children, firstElementChild: children[0] || null, nextElementSibling: null, parentElement: null };
  children.forEach((c, i) => {
    c.parentElement = node;
    c.nextElementSibling = children[i + 1] || null;
  });
  node.getElementsByTagName = () => {
    const out = [];
    const walk = (n) => n.children.forEach((c) => (out.push(c), walk(c)));
    walk(node);
    return out;
  };
  return node;
}

test('browser walk: same answers as the generic walk', () => {
  assert.deepEqual(S.classifyMutations([added(domEl('div', domEl('section', domEl('input'))))]), { rescan: true, custom: false });
  assert.deepEqual(S.classifyMutations([added(domEl('div', domEl('span', domEl('x-code-box'))))]), { rescan: true, custom: true });
  assert.deepEqual(S.classifyMutations([added(domEl('div', domEl('p'), domEl('span')))]), { rescan: false, custom: false });
  assert.deepEqual(S.classifyMutations([added(domEl('my-otp', domEl('input')))]), { rescan: true, custom: true });
  assert.deepEqual(S.classifyMutations([added(domEl('code-autofill-bar', domEl('input')))]), { rescan: false, custom: false });
  assert.deepEqual(S.classifyMutations([added(domEl('div', ...Array.from({ length: 6000 }, () => domEl('p'))))]), { rescan: true, custom: false });
  assert.equal(S.hasCustomElements(domEl('html', domEl('body', domEl('div', domEl('my-login-form'))))), true);
  assert.equal(S.hasCustomElements(domEl('html', domEl('body', domEl('code-autofill-bar')))), false);
  // deep and wide: the walk climbs back up and goes on with the next sibling
  const deep = domEl('div', domEl('ul', domEl('li', domEl('span'))), domEl('ol', domEl('li')), domEl('p', domEl('b', domEl('x-late'))));
  assert.deepEqual(S.classifyMutations([added(deep)]), { rescan: true, custom: true });
  assert.deepEqual(S.classifyMutations([added(domEl('div', domEl('ul', domEl('li')), domEl('p', domEl('iframe'))))]), { rescan: true, custom: false });
});
