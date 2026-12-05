'use strict';

(() => {
  if (window.__codeAutofillLoaded) return;
  window.__codeAutofillLoaded = true;

  // lib/scan.js is loaded before this file (manifest content_scripts). Which page a code belongs to, how it is
  // shown and whether it may be filled in or submitted without a click is decided by the service worker
  // (codehop-core, from the tab's URL as Chrome reports it) and arrives with each code as `view`.
  const Scan = self.CAScan;
  const { t, ago } = self.CAI18n;

  // ---------------------------------------------------------------------------
  // 1) Detecting code fields
  // ---------------------------------------------------------------------------

  const OTP_HINT = /(one[-_ ]?time|otp|totp|hotp|2fa|mfa|two[-_ ]?factor|verif|passcode|security[-_ ]?code|sicherheits|bestätig|bestaetig|einmal|auth(entication)?[-_ ]?code|login[-_ ]?code|sign[-_ ]?in[-_ ]?code|sms[-_ ]?code|smscode|\btan\b|mtan|pin|\botc\b|_otc|\bott|idvpin|totppin|confirmation[-_ ]?code|access[-_ ]?code|\bcode\b|[-_]code\b|code[-_]|código|codigo|\bkod\b|codice)/i;
  const NOT_OTP = /(zip|postal|postleit|\bplz\b|coupon|promo|voucher|gutschein|rabatt|discount|gift|captcha|search|suche|e-?mail|user(name)?|phone|telefon|handynummer|mobile[-_ ]?number|country|land|card|karte|cvv|cvc|csc|iban|bic|blz|street|straße|city|stadt|\bname\b|vorname|nachname|referral|invite|area[-_ ]?code|postcode|color|colour)/i;
  const FIELD_TYPES = new Set(['', 'text', 'tel', 'number', 'password', 'search']);

  function attrText(el) {
    const parts = [el.name, el.id, el.placeholder, el.getAttribute('aria-label'), el.getAttribute('data-testid'),
      el.getAttribute('autocomplete'), typeof el.className === 'string' ? el.className : '', labelText(el)];
    return parts.filter(Boolean).join(' ');
  }

  // During findOtpTarget: root -> Map(control -> labels), from one pass over the <label>s (label.control is the
  // inverse of input.labels, which searches the whole document again for every input)
  let labelIndex = null;

  function labelsOf(el) {
    if (!labelIndex || !el.isConnected) return el.labels;
    const root = el.getRootNode();
    let map = labelIndex.get(root);
    if (!map) {
      map = new Map();
      for (const l of root.querySelectorAll('label')) {
        const c = l.control;
        if (c) map.has(c) ? map.get(c).push(l) : map.set(c, [l]);
      }
      labelIndex.set(root, map);
    }
    return map.get(el) || [];
  }

  function labelText(el) {
    let t = '';
    const labels = labelsOf(el);
    if (labels) for (const l of labels) t += ' ' + l.textContent;
    const by = el.getAttribute('aria-labelledby');
    if (by) for (const id of by.split(/\s+/)) {
      const n = el.ownerDocument.getElementById(id);
      if (n) t += ' ' + n.textContent;
    }
    return t.trim().slice(0, 200);
  }

  const NOT_OTP_AUTOCOMPLETE = /(username|email|current-password|new-password|tel|postal|cc-)/;
  const PAGE_HINT = /(code|bestätig|verif|einmal|sicherheits|security)/i;
  // Fields need this score to count as code fields (otpScore, findOtpTarget)
  const MIN_SCORE = 5;

  // During findOtpTarget (the page cannot change meanwhile): visibility once per element, not once per code box
  let visibleMemo = null;

  function isVisible(el) {
    if (visibleMemo) {
      const known = visibleMemo.get(el);
      if (known !== undefined) return known;
    }
    const v = computeVisible(el);
    if (visibleMemo) visibleMemo.set(el, v);
    return v;
  }

  function computeVisible(el) {
    if (!el.isConnected || el.disabled || el.readOnly) return false;
    const r = el.getBoundingClientRect();
    if (r.width < 8 || r.height < 8) return false;
    const st = getComputedStyle(el);
    return st.visibility !== 'hidden' && st.display !== 'none' && Number(st.opacity) > 0.05;
  }

  /**
   * Scores one input field: 0 = no code field, higher = more certain. Only scores >= MIN_SCORE are
   * used, so a field that cannot reach it (even with the page-text bonus) returns 0 before layout is read.
   */
  function otpScore(el) {
    if (!(el instanceof HTMLInputElement)) return 0;
    if (!FIELD_TYPES.has((el.getAttribute('type') || '').toLowerCase())) return 0;
    const ac = (el.getAttribute('autocomplete') || '').toLowerCase();
    if (ac.includes('one-time-code')) return isVisible(el) ? 10 : 0;
    const text = attrText(el);
    const max = el.maxLength > 0 ? el.maxLength : 0;
    let score = 0;
    if (OTP_HINT.test(text)) score += 5;
    if (NOT_OTP.test(text)) score -= 6;
    if (max >= 4 && max <= 10) score += 2;
    const im = (el.getAttribute('inputmode') || '').toLowerCase();
    if (im === 'numeric' || im === 'decimal' || el.type === 'tel' || el.type === 'number') score += 1;
    if (el.type === 'password' && !OTP_HINT.test(text)) return 0; // ordinary password field
    if (ac && NOT_OTP_AUTOCOMPLETE.test(ac)) score -= 6;
    if (score + 2 < MIN_SCORE || !isVisible(el)) return 0;
    // Page text as a hint (e.g. "Enter code" as a heading)
    if (score < MIN_SCORE && PAGE_HINT.test(document.title + ' ' + nearbyText(el))) score += 2;
    return score;
  }

  function nearbyText(el) {
    let n = el;
    for (let i = 0; i < 3 && n.parentElement; i++) n = n.parentElement;
    return (n.innerText || '').slice(0, 400);
  }

  /** Several single-digit fields side by side (e.g. 6 boxes) */
  function findSplitGroup(el) {
    if (!(el instanceof HTMLInputElement) || el.maxLength !== 1 || !isVisible(el)) return null;
    let container = el.parentElement;
    for (let depth = 0; depth < 4 && container; depth++, container = container.parentElement) {
      const inputs = [...container.querySelectorAll('input')].filter(
        (i) => i.maxLength === 1 && FIELD_TYPES.has((i.getAttribute('type') || '').toLowerCase()) && isVisible(i)
      );
      if (inputs.length >= 4 && inputs.length <= 8) return inputs;
    }
    return null;
  }

  // Open shadow roots of custom elements, found once when they are added (lib/scan.js) instead of walking
  // every element of the page on each scan. Each one is observed like the page (by its own observer, so the
  // tracker can tell its changes from the page's), so changes inside it count.
  const OBSERVE = { childList: true, subtree: true, attributes: true, attributeFilter: [...Scan.FIELD_ATTRIBUTES] };
  let shadowObserver = null;
  const shadows = Scan.createShadowTracker({ onRoot: (root) => shadowObserver && shadowObserver.observe(root, OBSERVE) });

  function* allInputs() {
    yield* document.querySelectorAll('input');
    // search open shadow roots too
    // (most component shadow roots hold no input: one query without a list for those)
    for (const root of shadows.roots()) if (root.querySelector('input')) yield* root.querySelectorAll('input');
  }

  /**
   * @param {Element} [preferred] the field that has focus: if it is a code field itself (or one of a group of
   *   code boxes), it wins over a higher-scoring field elsewhere on the page
   * @returns {{kind:'single', el:HTMLInputElement} | {kind:'split', els:HTMLInputElement[]} | null}
   */
  function findOtpTarget(preferred) {
    visibleMemo = new Map();
    labelIndex = new Map();
    try {
      return searchOtpTarget(preferred);
    } finally {
      visibleMemo = labelIndex = null;
    }
  }

  function searchOtpTarget(preferred) {
    if (preferred instanceof HTMLInputElement) {
      const group = findSplitGroup(preferred);
      if (group) return { kind: 'split', els: group };
      if (otpScore(preferred) >= MIN_SCORE) return { kind: 'single', el: preferred };
    }
    let best = null;
    let bestScore = 0;
    const seenGroups = new Set();
    for (const el of allInputs()) {
      const group = findSplitGroup(el);
      if (group) {
        if (seenGroups.has(group[0])) continue;
        seenGroups.add(group[0]);
        const s = 7;
        if (s > bestScore) {
          best = { kind: 'split', els: group };
          bestScore = s;
        }
        continue;
      }
      const s = otpScore(el);
      if (s > bestScore) {
        best = { kind: 'single', el };
        bestScore = s;
      }
    }
    return bestScore >= MIN_SCORE ? best : null;
  }

  // ---------------------------------------------------------------------------
  // 2) Setting values so that React/Angular/Vue pick them up
  // ---------------------------------------------------------------------------

  const nativeSetter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;

  function setValue(el, value) {
    el.focus();
    nativeSetter.call(el, value);
    el.dispatchEvent(new InputEvent('input', { bubbles: true, composed: true, inputType: 'insertText', data: value }));
    el.dispatchEvent(new Event('change', { bubbles: true }));
  }

  function key(el, type, ch) {
    el.dispatchEvent(new KeyboardEvent(type, { key: ch, code: /\d/.test(ch) ? `Digit${ch}` : `Key${ch.toUpperCase()}`, bubbles: true, composed: true }));
  }

  function fillTarget(target, code) {
    if (target.kind === 'single') {
      setValue(target.el, code);
      return target.el.value === code || target.el.value.replace(/\D/g, '') === code;
    }
    const els = target.els;
    // Try a paste first: many code-box components spread the code themselves
    try {
      const dt = new DataTransfer();
      dt.setData('text/plain', code);
      els[0].focus();
      els[0].dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true }));
    } catch { /* ignore */ }
    const joined = () => els.map((e) => e.value).join('');
    if (joined() === code.slice(0, els.length)) return true;
    for (let i = 0; i < els.length && i < code.length; i++) {
      const ch = code[i];
      els[i].focus();
      key(els[i], 'keydown', ch);
      key(els[i], 'keypress', ch);
      setValue(els[i], ch);
      key(els[i], 'keyup', ch);
    }
    return joined() === code.slice(0, els.length);
  }

  // ---------------------------------------------------------------------------
  // 3) Automatic submit, only when the code belongs to the page
  // ---------------------------------------------------------------------------

  const SUBMIT_TEXT = /^(weiter|bestätigen|bestaetigen|verifizieren|überprüfen|prüfen|anmelden|einloggen|fortfahren|absenden|senden|ok|verify|next|submit|continue|confirm|sign in|log ?in|done|fertig|code bestätigen|code senden|verify code|confirm code|ja|yes)$/i;
  const NOT_SUBMIT = /(resend|erneut|neuen code|nochmal|cancel|abbrechen|zurück|back|andere|another|different|hilfe|help|problem)/i;

  function findSubmitButton(field) {
    const form = field.form || field.closest('form');
    const scope = form || field.getRootNode();
    const buttons = [...scope.querySelectorAll('button, input[type=submit], input[type=button], [role=button]')].filter(
      (b) => isVisible(b) && !b.disabled && b.getAttribute('aria-disabled') !== 'true'
    );
    const label = (b) => (b.innerText || b.value || b.getAttribute('aria-label') || '').trim();
    return (
      buttons.find((b) => b.id === 'idSIButton9') || // Microsoft-Login
      buttons.find((b) => (b.type === 'submit' || b.getAttribute('type') === 'submit') && !NOT_SUBMIT.test(label(b))) ||
      buttons.find((b) => SUBMIT_TEXT.test(label(b)) && !NOT_SUBMIT.test(label(b))) ||
      null
    );
  }

  let pendingSubmit = 0;

  function submitAfterFill(field) {
    const startUrl = location.href;
    clearTimeout(pendingSubmit);
    pendingSubmit = setTimeout(() => {
      pendingSubmit = 0;
      // Many pages submit on their own once the code is complete: then do nothing more
      if (location.href !== startUrl || !field.isConnected || !isVisible(field)) return;
      const btn = findSubmitButton(field);
      if (btn) btn.click();
      else {
        const form = field.form || field.closest('form');
        if (form && form.requestSubmit) form.requestSubmit();
        else field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', keyCode: 13, bubbles: true }));
      }
    }, 700);
  }

  // ---------------------------------------------------------------------------
  // 4) Suggestion bar (like the bar above a phone keyboard)
  // ---------------------------------------------------------------------------

  let bar = null;
  let barFor = null;

  function ensureBar() {
    if (bar) return bar;
    const host = document.createElement('code-autofill-bar');
    host.style.cssText = 'all:initial;position:fixed;z-index:2147483647;left:0;top:0;';
    const root = host.attachShadow({ mode: 'closed' });
    root.innerHTML = `
      <style>
        .bar{display:flex;gap:6px;align-items:center;padding:6px;border-radius:12px;background:#1f1f1f;color:#fff;
             font:500 14px/1.2 system-ui,-apple-system,"Segoe UI",Roboto,sans-serif;box-shadow:0 6px 24px rgba(0,0,0,.28);
             max-width:min(92vw,560px);box-sizing:border-box;overflow-x:auto;scrollbar-width:thin;scrollbar-color:#80868b transparent}
        .chip{all:unset;cursor:pointer;display:flex;flex-direction:column;gap:2px;padding:6px 12px;border-radius:9px;background:#2f2f2f;white-space:nowrap;box-sizing:border-box;flex:none;max-width:100%}
        .chip:hover,.chip:focus-visible{background:#3d3d3d;outline:2px solid #8ab4f8}
        .chip.match{background:#1b3a5c}
        .chip.warn{background:#4a2a12}
        .chip.warn .meta{color:#ffcc80}
        .chip[aria-pressed=true]{outline:2px solid #ffcc80}
        .code{font:600 16px/1.1 ui-monospace,"Cascadia Mono",Consolas,monospace;letter-spacing:.08em}
        .meta{font-size:11px;color:#bdbdbd}
        .code,.meta{overflow:hidden;text-overflow:ellipsis}
        .close{all:unset;cursor:pointer;color:#bdbdbd;padding:4px 8px;margin-left:auto;position:sticky;right:0;background:#1f1f1f;font-size:16px;border-radius:6px}
        .close:hover,.close:focus-visible{color:#fff;outline:2px solid #8ab4f8}
        .toast{padding:8px 12px}
        .act{all:unset;cursor:pointer;padding:6px 10px;border-radius:8px;background:#2f2f2f;color:#8ab4f8;white-space:nowrap}
        .act:hover,.act:focus-visible{background:#3d3d3d;outline:2px solid #8ab4f8}
        .sr{position:absolute;width:1px;height:1px;margin:-1px;padding:0;overflow:hidden;clip-path:inset(50%);white-space:nowrap;border:0}
      </style>
      <div class="bar" part="bar" role="toolbar" aria-orientation="horizontal"></div>
      <div class="sr" role="status" aria-live="polite" aria-atomic="true"></div>`;
    const el = root.querySelector('.bar');
    el.setAttribute('aria-label', t('barLabel'));
    const live = root.querySelector('.sr');
    (document.body || document.documentElement).appendChild(host);
    // Top layer (Popover API), so the page's dialogs do not cover the bar
    try {
      host.setAttribute('popover', 'manual');
      host.style.cssText += 'margin:0;padding:0;border:0;background:transparent;inset:auto;overflow:visible;';
    } catch {}
    el.addEventListener('keydown', onBarKey);
    bar = { host, root, el, live };
    return bar;
  }

  function barVisible() {
    return !!bar && bar.host.style.display !== 'none' && bar.host.isConnected;
  }

  /** Focus is on one of the bar's buttons (the closed shadow root shows up as its host element) */
  function focusInBar() {
    return !!bar && document.activeElement === bar.host;
  }

  /** Polite announcement for screen readers; set after a tick so a freshly shown region is picked up */
  function announce(text) {
    if (!bar) return;
    bar.live.textContent = '';
    setTimeout(() => {
      if (bar) bar.live.textContent = text;
    }, 60);
  }

  function showHost() {
    bar.host.style.display = 'block';
    try {
      if (bar.host.showPopover && !bar.host.matches(':popover-open')) bar.host.showPopover();
    } catch {}
  }

  function hideBar() {
    if (bar) {
      const back = barFor || (currentTarget && anchorOf(currentTarget));
      const refocus = focusInBar() && back && back.isConnected ? back : null;
      try {
        if (bar.host.hidePopover && bar.host.matches(':popover-open')) bar.host.hidePopover();
      } catch {}
      bar.host.style.display = 'none';
      if (refocus) refocus.focus();
    }
    barFor = null;
  }

  /** Hide the bar for a minute (close button, Escape) */
  function dismissBar() {
    dismissedUntil = Date.now() + 60_000;
    hideBar();
  }

  function positionBar(anchor) {
    const r = anchor.getBoundingClientRect();
    const b = bar.el.getBoundingClientRect();
    let top = r.bottom + 6;
    if (top + b.height > innerHeight - 4) top = Math.max(4, r.top - b.height - 6);
    let left = Math.min(Math.max(4, r.left), innerWidth - b.width - 4);
    bar.host.style.top = `${top}px`;
    bar.host.style.left = `${left}px`;
  }

  /** Buttons of the toolbar in order, for arrow-key navigation (one tab stop: roving tabindex) */
  function barButtons() {
    return bar ? [...bar.el.querySelectorAll('button')] : [];
  }

  function focusBarButton(index) {
    const list = barButtons();
    if (!list.length) return;
    const i = (index + list.length) % list.length;
    list.forEach((b, n) => (b.tabIndex = n === i ? 0 : -1));
    list[i].focus();
  }

  /** Keyboard inside the toolbar: arrows and Home/End move, Escape closes, Enter/Space press (native) */
  function onBarKey(e) {
    const list = barButtons();
    const i = list.indexOf(bar.root.activeElement);
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      dismissBar();
    } else if (e.key === 'ArrowRight' || e.key === 'ArrowDown') {
      e.preventDefault();
      focusBarButton(i + 1);
    } else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') {
      e.preventDefault();
      focusBarButton(i - 1);
    } else if (e.key === 'Home') {
      e.preventDefault();
      focusBarButton(0);
    } else if (e.key === 'End') {
      e.preventDefault();
      focusBarButton(list.length - 1);
    }
  }

  function label(c) {
    const src = c.source === 'sms' ? 'SMS' : c.source === 'gmail' ? 'Gmail' : c.source === 'outlook' ? 'Outlook' : c.source;
    const who = c.serviceName || (c.from || '').replace(/<.*>/, '').trim() || t('unknownSender');
    return `${who} · ${src} · ${ago(c.receivedAt)}`;
  }

  function showBar(target, list) {
    const anchor = target.kind === 'single' ? target.el : target.els[0];
    if (!list.length) return hideBar();
    ensureBar();
    clearTimeout(toastTimer);
    bar.el.textContent = '';
    for (const c of list.slice(0, 4)) {
      const view = viewOf(c);
      const foreign = view.foreign;
      const chip = document.createElement('button');
      chip.type = 'button';
      chip.className = 'chip' + (view.match ? ' match' : '') + (foreign ? ' warn' : '');
      const code = document.createElement('span');
      code.className = 'code';
      // Guard against fake login pages: a code of another service is shown only after a confirming click
      code.textContent = view.display;
      const meta = document.createElement('span');
      meta.className = 'meta';
      meta.textContent = foreign ? t('barForeignMeta', [c.serviceName || t('codeFallback'), c.serviceName || c.domains[0]]) : label(c);
      chip.title = foreign ? t('barForeignTitle') : t('barFillIn');
      chip.append(code, meta);
      if (foreign) {
        // Masked digits are not read out as bullets; the two-step state is exposed as a toggle
        chip.setAttribute('aria-label', `${t('barMaskedCode', String(c.code).slice(-2))}. ${meta.textContent}`);
        chip.setAttribute('aria-pressed', 'false');
      }
      chip.addEventListener('mousedown', (e) => e.preventDefault()); // keep the focus in the field
      let armed = !foreign;
      chip.addEventListener('click', () => {
        if (!armed) {
          armed = true;
          code.textContent = c.code;
          meta.textContent = t('barConfirm');
          chip.setAttribute('aria-pressed', 'true');
          chip.setAttribute('aria-label', `${c.code}. ${t('barConfirm')}`);
          announce(t('barConfirmLive', c.serviceName || t('codeFallback')));
          return;
        }
        if (fillTarget(target, c.code)) {
          markUsed(c);
          hideBar();
        }
      });
      bar.el.appendChild(chip);
    }
    const close = document.createElement('button');
    close.type = 'button';
    close.className = 'close';
    close.textContent = '×';
    close.title = t('barHide');
    close.setAttribute('aria-label', t('barHide'));
    close.addEventListener('mousedown', (e) => e.preventDefault());
    close.addEventListener('click', dismissBar);
    bar.el.appendChild(close);
    barButtons().forEach((b, n) => (b.tabIndex = n === 0 ? 0 : -1));
    showHost();
    barFor = anchor;
    positionBar(anchor);
  }

  let toastTimer = 0;

  /**
   * Short confirmation under the field, also announced to screen readers.
   * @param {string} text
   * @param {{label:string, onClick:function}} [action] optional button next to the text
   */
  function toast(text, action) {
    ensureBar();
    bar.el.textContent = '';
    const msg = document.createElement('div');
    msg.className = 'toast';
    msg.textContent = text;
    bar.el.appendChild(msg);
    if (action) {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'act';
      btn.textContent = action.label;
      btn.addEventListener('mousedown', (e) => e.preventDefault());
      btn.addEventListener('click', action.onClick);
      bar.el.appendChild(btn);
    }
    showHost();
    if (barFor || currentTarget) positionBar(barFor || anchorOf(currentTarget));
    announce(action ? `${text}. ${action.label}` : text);
    clearTimeout(toastTimer);
    toastTimer = setTimeout(hideBar, action ? 8000 : 3500);
  }

  /** After an automatic submit: offer to stop doing that on this site (stored by the service worker) */
  function offerNoAutoSubmit(text) {
    if (!site) return toast(text); // localhost, IP addresses: no site to store
    toast(text, {
      label: t('toastNoAutoSubmit'),
      onClick: () => {
        clearTimeout(pendingSubmit); // not sent yet: keep the code in the field, the user submits
        chrome.runtime
          .sendMessage({ type: 'no-auto-submit' })
          .then((r) => {
            if (r && r.ok) {
              noAutoSubmitHere = true;
              toast(t('toastNoAutoSubmitSaved', r.site));
            }
          })
          .catch(() => {});
      },
    });
  }

  // ---------------------------------------------------------------------------
  // 5) Flow
  // ---------------------------------------------------------------------------

  const filledIds = new Set();
  let codes = [];
  let site = null; // registrable domain of the tab's page, from the service worker
  let noAutoSubmitHere = false; // the user chose "don't auto-submit on this site" on this page
  let currentTarget = null;
  let reported = false;
  let dismissedUntil = 0;

  function anchorOf(t) {
    return t.kind === 'single' ? t.el : t.els[0];
  }

  // A code without the worker's decisions (should not happen) is treated as foreign and never used on its own
  const NO_VIEW = { match: false, foreign: true, display: '••••••', autoFill: false, autoSubmit: false };

  /** The service worker's decisions for this code on the tab's top-level page (a frame on another site counts as that page) */
  function viewOf(c) {
    return (c && c.view) || NO_VIEW;
  }

  function takeCodes(resp) {
    codes = Array.isArray(resp.codes) ? resp.codes : [];
    if ('site' in resp) site = resp.site || null;
  }

  function usable() {
    const now = Date.now();
    return codes.filter((c) => !c.used && c.expiresAt > now && !filledIds.has(c.id));
  }

  function markUsed(c) {
    filledIds.add(c.id);
    chrome.runtime.sendMessage({ type: 'used', id: c.id }).catch(() => {});
  }

  function tryAuto() {
    if (!currentTarget || !anchorOf(currentTarget).isConnected) return false;
    const anchor = anchorOf(currentTarget);
    if (currentTarget.kind === 'single' && anchor.value && anchor.value.length >= 4) return false; // already filled in
    // Origin binding, freshness and the finance / TAN / spam / unverified rules: decided by the service worker
    const match = usable().find((c) => viewOf(c).autoFill);
    if (!match) return false;
    if (!fillTarget(currentTarget, match.code)) return false;
    markUsed(match);
    if (viewOf(match).autoSubmit && !noAutoSubmitHere) {
      submitAfterFill(currentTarget.kind === 'single' ? anchor : currentTarget.els[currentTarget.els.length - 1]);
      chrome.runtime.sendMessage({ type: 'auto-submitted' }).catch(() => {});
      offerNoAutoSubmit(t('toastFilledSubmitted', match.serviceName || match.from));
    } else toast(t('toastFilled', match.serviceName || match.from));
    return true;
  }

  function refreshBar() {
    if (!currentTarget || Date.now() < dismissedUntil) return;
    const list = usable();
    const anchor = anchorOf(currentTarget);
    const focused = document.activeElement === anchor || (currentTarget.kind === 'split' && currentTarget.els.includes(document.activeElement));
    if (list.length && (focused || barFor === anchor)) showBar(currentTarget, list);
  }

  function onCodes(resp, newCodeId) {
    if (!resp) return;
    takeCodes(resp);
    if (!currentTarget) return;
    if (tryAuto()) return;
    // A new code that does not belong to the page: show the bar anyway (like a phone keyboard)
    if (newCodeId && usable().some((c) => c.id === newCodeId) && Date.now() >= dismissedUntil) showBar(currentTarget, usable());
    else refreshBar();
  }

  /** This frame no longer shows the code field it reported: the tab stops waiting for a code (background.js) */
  function reportGone() {
    if (!reported) return;
    reported = false;
    chrome.runtime.sendMessage({ type: 'otp-field-gone' }).catch(() => {});
  }

  function scan(preferred) {
    const t = findOtpTarget(preferred);
    if (!t) {
      currentTarget = null;
      reportGone();
      return;
    }
    const changed = !currentTarget || anchorOf(currentTarget) !== anchorOf(t);
    currentTarget = t;
    if (changed || !reported) {
      reported = true;
      chrome.runtime.sendMessage({ type: 'otp-field', hostname: location.hostname }).then((r) => onCodes(r, null)).catch(() => {});
    }
  }

  const targetGone = () => !!currentTarget && !anchorOf(currentTarget).isConnected;

  // At most one rescan per second, and only when the page added inputs, iframes or custom elements with an
  // open shadow root (or changed an input's type/autocomplete/hidden, or removed the code field).
  // Class or style changes alone never rescan; added subtrees are walked once, at the tick, not per batch.
  const scheduleLook = Scan.createThrottle(() => {
    if (shadows.look() || targetGone()) scan();
    if (shadows.settling()) scheduleLook(); // new components: look inside them once more a second later
  }, { intervalMs: 1000, delayMs: 100 });

  new MutationObserver((mutations) => {
    if (shadows.note(mutations) || targetGone()) scheduleLook();
  }).observe(document.documentElement, OBSERVE);
  shadowObserver = new MutationObserver((mutations) => {
    if (shadows.note(mutations, true) || targetGone()) scheduleLook();
  });

  // Leaving the page (or into the back/forward cache): the tab no longer waits for a code from this frame.
  // Back from the cache: report the field again.
  addEventListener('pagehide', reportGone);
  addEventListener('pageshow', (e) => {
    if (!e.persisted) return;
    reported = false;
    scan();
  });

  document.addEventListener('focusin', (e) => {
    const el = e.composedPath ? e.composedPath()[0] : e.target;
    if (!(el instanceof HTMLInputElement)) return;
    if (!currentTarget || (anchorOf(currentTarget) !== el && !(currentTarget.kind === 'split' && currentTarget.els.includes(el)))) scan(el);
    if (currentTarget) {
      chrome.runtime.sendMessage({ type: 'get-codes' }).then((r) => onCodes(r, null)).catch(() => {});
      return;
    }
    // No detected code field, but a very fresh code (< 3 min): offer it anyway. Fields that can never get
    // the offer do not wake the service worker; a frame that had a code field still asks (keeps its mail burst).
    const offerable = () => FIELD_TYPES.has((el.getAttribute('type') || '').toLowerCase()) && !NOT_OTP.test(attrText(el));
    if (!reported && !offerable()) return;
    chrome.runtime.sendMessage({ type: 'get-codes' }).then((r) => {
      if (!r) return;
      takeCodes(r);
      const fresh = usable().filter((c) => Date.now() - c.receivedAt < 3 * 60 * 1000);
      if (fresh.length && offerable() && !el.value) {
        showBar({ kind: 'single', el }, fresh);
      }
    }).catch(() => {});
  }, true);

  document.addEventListener('focusout', () => setTimeout(() => {
    const a = document.activeElement;
    if (bar && a !== barFor && !focusInBar() && !(currentTarget && currentTarget.kind === 'split' && currentTarget.els.includes(a))) hideBar();
  }, 150), true);

  function inTarget(el) {
    return !!currentTarget && (anchorOf(currentTarget) === el || (currentTarget.kind === 'split' && currentTarget.els.includes(el)));
  }

  // Keyboard from the code field: Alt+ArrowDown moves into the suggestion bar, Escape closes it.
  // Both only act while the bar belongs to this field, otherwise the page keeps the key.
  document.addEventListener('keydown', (e) => {
    const el = e.composedPath ? e.composedPath()[0] : e.target;
    if (!(el instanceof HTMLInputElement)) return;
    const ours = barVisible() && barFor && (el === barFor || inTarget(el));
    if (e.key === 'Escape' && ours) {
      e.preventDefault();
      e.stopPropagation();
      dismissBar();
    } else if (e.altKey && !e.ctrlKey && !e.metaKey && e.key === 'ArrowDown') {
      // A dismissed or not yet shown bar opens again on request
      if (!ours && inTarget(el) && usable().length) {
        dismissedUntil = 0;
        showBar(currentTarget, usable());
      }
      if (!barVisible() || !bar.el.querySelector('button')) return; // a code, or the toast's action
      e.preventDefault();
      e.stopPropagation();
      focusBarButton(0);
    }
  }, true);

  addEventListener('scroll', () => barFor && bar && bar.host.style.display !== 'none' && positionBar(barFor), true);
  addEventListener('resize', () => barFor && bar && bar.host.style.display !== 'none' && positionBar(barFor));

  /**
   * The focused element, inside open shadow roots too (document.activeElement is only the outermost host).
   * Hosts on the way are tracked from now on, so the scan also looks into their shadow roots.
   */
  function deepActiveElement() {
    let a = document.activeElement;
    for (let i = 0; i < 32 && a && a.shadowRoot; i++) {
      shadows.adopt(a);
      if (!a.shadowRoot.activeElement) break;
      a = a.shadowRoot.activeElement;
    }
    return a;
  }

  /**
   * "Fill on this page" from the popup: fill the code field of this frame through the same path as a click
   * in the suggestion bar. The popup names the code; the service worker hands it out only if it belongs to the
   * tab's page.
   */
  async function fillFromPopup(id) {
    const r = await chrome.runtime.sendMessage({ type: 'code-for-page', id }).catch(() => null);
    if (!r || !r.ok) return { ok: false, reason: (r && r.reason) || 'foreign' };
    if (!currentTarget || !fillTarget(currentTarget, r.code)) return { ok: false, reason: 'fill' };
    markUsed(r);
    hideBar();
    return { ok: true };
  }

  chrome.runtime.onMessage.addListener((msg, sender, sendResponse) => {
    if (msg.type === 'codes') onCodes(msg, msg.newCodeId);
    else if (msg.type === 'fill' && sender.id === chrome.runtime.id && !sender.tab) {
      if (!currentTarget || !anchorOf(currentTarget).isConnected) scan(deepActiveElement());
      if (!currentTarget || typeof msg.id !== 'string') return; // frames without a code field stay silent
      fillFromPopup(msg.id).then(sendResponse);
      return true; // the frame with the field answers
    }
  });

  shadows.inspect(document.documentElement); // open shadow roots already in the page (observed from now on)
  scan();
  if (shadows.settling()) scheduleLook(); // components that may still attach a shadow root (no mutation tells)
})();
