'use strict';

// Translation helper shared by the service worker, the content script, the popup and the options page.
// Strings live in _locales/<lang>/messages.json and are read with chrome.i18n.getMessage; English is the
// default locale. Text wrapped in backticks inside a message is rendered as <code> by apply().

(function (root) {
  /** Message `key` with optional substitutions; falls back to the key so a missing string is visible */
  function t(key, subs) {
    const i18n = typeof chrome !== 'undefined' && chrome.i18n;
    const list = subs == null ? undefined : [].concat(subs).map(String);
    return (i18n && i18n.getMessage(key, list)) || key;
  }

  /** Fill `el` with `text`, turning `backtick` spans into <code> elements (no innerHTML) */
  function fill(el, text) {
    el.textContent = '';
    text.split('`').forEach((part, i) => {
      if (!part) return;
      if (i % 2) {
        const code = el.ownerDocument.createElement('code');
        code.textContent = part;
        el.appendChild(code);
      } else el.appendChild(el.ownerDocument.createTextNode(part));
    });
  }

  const ATTRS = { 'data-i18n-title': 'title', 'data-i18n-aria-label': 'aria-label', 'data-i18n-placeholder': 'placeholder' };

  /** Translate a page: `lang`, the <title>, [data-i18n] text and [data-i18n-*] attributes */
  function apply(doc) {
    doc.documentElement.lang = t('htmlLang');
    for (const el of doc.querySelectorAll('[data-i18n]')) fill(el, t(el.getAttribute('data-i18n')));
    for (const [attr, target] of Object.entries(ATTRS)) {
      for (const el of doc.querySelectorAll(`[${attr}]`)) el.setAttribute(target, t(el.getAttribute(attr)));
    }
  }

  /** "just now" or "5 min ago" for a timestamp in ms */
  function ago(ts, now = Date.now()) {
    const mins = Math.max(0, Math.round((now - ts) / 60000));
    return mins ? t('timeMinutesAgo', mins) : t('timeJustNow');
  }

  root.CAI18n = { t, apply, ago };
})(typeof self !== 'undefined' ? self : globalThis);
