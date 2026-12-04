'use strict';

(() => {
  if (window.__codeAutofillLoaded) return;
  window.__codeAutofillLoaded = true;

  // lib/origin.js and lib/scan.js are loaded before this file (manifest content_scripts)
  const Origin = self.CAOrigin;
  const Scan = self.CAScan;

  // ---------------------------------------------------------------------------
  // 1) Code-Felder erkennen
  // ---------------------------------------------------------------------------

  const OTP_HINT = /(one[-_ ]?time|otp|totp|hotp|2fa|mfa|two[-_ ]?factor|verif|passcode|security[-_ ]?code|sicherheits|bestätig|bestaetig|einmal|auth(entication)?[-_ ]?code|login[-_ ]?code|sign[-_ ]?in[-_ ]?code|sms[-_ ]?code|smscode|\btan\b|mtan|pin|\botc\b|_otc|\bott|idvpin|totppin|confirmation[-_ ]?code|access[-_ ]?code|\bcode\b|[-_]code\b|code[-_]|código|codigo|\bkod\b|codice)/i;
  const NOT_OTP = /(zip|postal|postleit|\bplz\b|coupon|promo|voucher|gutschein|rabatt|discount|gift|captcha|search|suche|e-?mail|user(name)?|phone|telefon|handynummer|mobile[-_ ]?number|country|land|card|karte|cvv|cvc|csc|iban|bic|blz|street|straße|city|stadt|\bname\b|vorname|nachname|referral|invite|area[-_ ]?code|postcode|color|colour)/i;
  const FIELD_TYPES = new Set(['', 'text', 'tel', 'number', 'password', 'search']);

  function attrText(el) {
    const parts = [el.name, el.id, el.placeholder, el.getAttribute('aria-label'), el.getAttribute('data-testid'),
      el.getAttribute('autocomplete'), typeof el.className === 'string' ? el.className : '', labelText(el)];
    return parts.filter(Boolean).join(' ');
  }

  function labelText(el) {
    let t = '';
    if (el.labels) for (const l of el.labels) t += ' ' + l.textContent;
    const by = el.getAttribute('aria-labelledby');
    if (by) for (const id of by.split(/\s+/)) {
      const n = el.ownerDocument.getElementById(id);
      if (n) t += ' ' + n.textContent;
    }
    return t.trim().slice(0, 200);
  }

  function isVisible(el) {
    if (!el.isConnected || el.disabled || el.readOnly) return false;
    const r = el.getBoundingClientRect();
    if (r.width < 8 || r.height < 8) return false;
    const st = getComputedStyle(el);
    return st.visibility !== 'hidden' && st.display !== 'none' && Number(st.opacity) > 0.05;
  }

  /** Bewertet ein einzelnes Eingabefeld: 0 = kein Code-Feld, höher = sicherer. */
  function otpScore(el) {
    if (!(el instanceof HTMLInputElement)) return 0;
    if (!FIELD_TYPES.has((el.getAttribute('type') || '').toLowerCase())) return 0;
    if (!isVisible(el)) return 0;
    const ac = (el.getAttribute('autocomplete') || '').toLowerCase();
    if (ac.includes('one-time-code')) return 10;
    const text = attrText(el);
    const max = el.maxLength > 0 ? el.maxLength : 0;
    let score = 0;
    if (OTP_HINT.test(text)) score += 5;
    if (NOT_OTP.test(text)) score -= 6;
    if (max >= 4 && max <= 10) score += 2;
    const im = (el.getAttribute('inputmode') || '').toLowerCase();
    if (im === 'numeric' || im === 'decimal' || el.type === 'tel' || el.type === 'number') score += 1;
    if (el.type === 'password' && !OTP_HINT.test(text)) return 0; // normales Passwortfeld
    if (ac && /(username|email|current-password|new-password|tel|postal|cc-)/.test(ac)) score -= 6;
    // Seitentext als Hinweis (z. B. "Code eingeben" als Überschrift)
    if (score >= 2 && score < 5 && /(code|bestätig|verif|einmal|sicherheits|security)/i.test(document.title + ' ' + nearbyText(el))) score += 2;
    return score;
  }

  function nearbyText(el) {
    let n = el;
    for (let i = 0; i < 3 && n.parentElement; i++) n = n.parentElement;
    return (n.innerText || '').slice(0, 400);
  }

  /** Mehrere Einzel-Ziffern-Felder nebeneinander (z. B. 6 Kästchen) */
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

  // Open shadow roots are only walked once the page has custom elements (checked once, then kept up to date
  // from the mutations), so plain pages skip the walk over every element.
  let customElements = false;

  function* allInputs(root) {
    yield* root.querySelectorAll('input');
    if (!customElements) return;
    // offene Shadow-DOMs mit durchsuchen
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_ELEMENT);
    let n;
    while ((n = walker.nextNode())) if (n.shadowRoot) yield* allInputs(n.shadowRoot);
  }

  /** @returns {{kind:'single', el:HTMLInputElement} | {kind:'split', els:HTMLInputElement[]} | null} */
  function findOtpTarget() {
    let best = null;
    let bestScore = 0;
    const seenGroups = new Set();
    for (const el of allInputs(document)) {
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
    return bestScore >= 5 ? best : null;
  }

  // ---------------------------------------------------------------------------
  // 2) Werte so setzen, dass React/Angular/Vue sie übernehmen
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
    // Erst Einfügen probieren – viele Kästchen-Komponenten verteilen den Code selbst
    try {
      const dt = new DataTransfer();
      dt.setData('text/plain', code);
      els[0].focus();
      els[0].dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true }));
    } catch { /* ignorieren */ }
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
  // 3) Automatisch absenden – nur wenn der Code zur Seite passt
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

  function submitAfterFill(field) {
    const startUrl = location.href;
    setTimeout(() => {
      // Viele Seiten schicken bei vollständigem Code selbst ab – dann nichts mehr tun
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
  // 4) Vorschlagsleiste (wie die Leiste über der Handy-Tastatur)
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
             max-width:min(92vw,560px);overflow-x:auto;scrollbar-width:none}
        .chip{all:unset;cursor:pointer;display:flex;flex-direction:column;gap:2px;padding:6px 12px;border-radius:9px;background:#2f2f2f;white-space:nowrap}
        .chip:hover,.chip:focus-visible{background:#3d3d3d;outline:2px solid #8ab4f8}
        .chip.match{background:#1b3a5c}
        .chip.warn{background:#4a2a12}
        .chip.warn .meta{color:#ffcc80}
        .code{font:600 16px/1.1 ui-monospace,"Cascadia Mono",Consolas,monospace;letter-spacing:.08em}
        .meta{font-size:11px;color:#bdbdbd}
        .close{all:unset;cursor:pointer;color:#9e9e9e;padding:4px 8px;font-size:16px}
        .close:hover{color:#fff}
        .toast{padding:8px 12px}
      </style>
      <div class="bar" part="bar"></div>`;
    const el = root.querySelector('.bar');
    (document.body || document.documentElement).appendChild(host);
    // Oberste Ebene (Popover-API), damit Dialoge der Seite die Leiste nicht verdecken
    try {
      host.setAttribute('popover', 'manual');
      host.style.cssText += 'margin:0;padding:0;border:0;background:transparent;inset:auto;overflow:visible;';
    } catch {}
    bar = { host, root, el };
    return bar;
  }

  function showHost() {
    bar.host.style.display = 'block';
    try {
      if (bar.host.showPopover && !bar.host.matches(':popover-open')) bar.host.showPopover();
    } catch {}
  }

  function hideBar() {
    if (bar) {
      try {
        if (bar.host.hidePopover && bar.host.matches(':popover-open')) bar.host.hidePopover();
      } catch {}
      bar.host.style.display = 'none';
    }
    barFor = null;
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

  function label(c) {
    const src = c.source === 'sms' ? 'SMS' : c.source === 'gmail' ? 'Gmail' : c.source === 'outlook' ? 'Outlook' : c.source;
    const who = c.serviceName || (c.from || '').replace(/<.*>/, '').trim() || 'Unbekannt';
    const mins = Math.max(0, Math.round((Date.now() - c.receivedAt) / 60000));
    return `${who} · ${src} · ${mins ? `vor ${mins} Min.` : 'gerade eben'}`;
  }

  function showBar(target, list) {
    const anchor = target.kind === 'single' ? target.el : target.els[0];
    if (!list.length) return hideBar();
    ensureBar();
    bar.el.textContent = '';
    for (const c of list.slice(0, 4)) {
      const here = pageHost();
      const foreign = Origin.foreignHere(c, here);
      const chip = document.createElement('button');
      chip.className = 'chip' + (Origin.matchesHere(c, here) ? ' match' : '') + (foreign ? ' warn' : '');
      const code = document.createElement('span');
      code.className = 'code';
      // Schutz vor gefälschten Login-Seiten: Code eines anderen Dienstes erst nach Bestätigung zeigen
      code.textContent = Origin.displayCode(c, here);
      const meta = document.createElement('span');
      meta.className = 'meta';
      meta.textContent = foreign ? `Achtung: ${c.serviceName || 'Code'}-Code, diese Seite ist nicht ${c.serviceName || c.domains[0]}` : label(c);
      chip.title = foreign ? 'Achtung: Der Code gehört zu einem anderen Dienst. Zweimal klicken zum Einfügen.' : 'Code einfügen';
      chip.append(code, meta);
      chip.addEventListener('mousedown', (e) => e.preventDefault()); // Fokus im Feld lassen
      let armed = !foreign;
      chip.addEventListener('click', () => {
        if (!armed) {
          armed = true;
          code.textContent = c.code;
          meta.textContent = 'Wirklich hier einfügen? Nochmal klicken';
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
    close.className = 'close';
    close.textContent = '×';
    close.title = 'Ausblenden';
    close.addEventListener('mousedown', (e) => e.preventDefault());
    close.addEventListener('click', () => {
      dismissedUntil = Date.now() + 60_000;
      hideBar();
    });
    bar.el.appendChild(close);
    showHost();
    barFor = anchor;
    positionBar(anchor);
  }

  function toast(text) {
    ensureBar();
    bar.el.innerHTML = '';
    const t = document.createElement('div');
    t.className = 'toast';
    t.textContent = text;
    bar.el.appendChild(t);
    showHost();
    if (barFor || currentTarget) positionBar(barFor || anchorOf(currentTarget));
    setTimeout(hideBar, 3500);
  }

  // ---------------------------------------------------------------------------
  // 5) Ablauf
  // ---------------------------------------------------------------------------

  const filledIds = new Set();
  let codes = [];
  let autoSubmit = true;
  let currentTarget = null;
  let reported = false;
  let dismissedUntil = 0;
  let topHost = '';

  function anchorOf(t) {
    return t.kind === 'single' ? t.el : t.els[0];
  }

  // Maßgeblich ist die Adresse der Hauptseite (vom Hintergrundskript geliefert). Ein Microsoft-Login
  // in einem Frame auf einer fremden Seite zählt damit NICHT als Microsoft.
  function pageHost() {
    if (topHost) return topHost;
    try {
      return window.top.location.hostname;
    } catch {
      return window === window.top ? location.hostname : '';
    }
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
    if (currentTarget.kind === 'single' && anchor.value && anchor.value.length >= 4) return false; // schon ausgefüllt
    const here = pageHost();
    // Origin binding, freshness and the finance / TAN / spam / unverified rules live in lib/origin.js
    const match = usable().find((c) => Origin.shouldAutoFill(c, here));
    if (!match) return false;
    if (!fillTarget(currentTarget, match.code)) return false;
    markUsed(match);
    if (Origin.shouldAutoSubmit(match, here, { autoSubmit })) {
      submitAfterFill(currentTarget.kind === 'single' ? anchor : currentTarget.els[currentTarget.els.length - 1]);
      toast(`Code von ${match.serviceName || match.from} eingefügt und bestätigt`);
    } else toast(`Code von ${match.serviceName || match.from} eingefügt`);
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
    codes = resp.codes || [];
    autoSubmit = resp.autoSubmit !== false;
    if (resp.topHost) topHost = resp.topHost;
    if (!currentTarget) return;
    if (tryAuto()) return;
    // Neuer Code, der nicht zur Seite passt: Leiste trotzdem anzeigen (wie die Handy-Tastatur)
    if (newCodeId && usable().some((c) => c.id === newCodeId) && Date.now() >= dismissedUntil) showBar(currentTarget, usable());
    else refreshBar();
  }

  function scan() {
    const t = findOtpTarget();
    if (!t) {
      currentTarget = null;
      return;
    }
    const changed = !currentTarget || anchorOf(currentTarget) !== anchorOf(t);
    currentTarget = t;
    if (changed || !reported) {
      reported = true;
      chrome.runtime.sendMessage({ type: 'otp-field', hostname: location.hostname }).then((r) => onCodes(r, null)).catch(() => {});
    }
  }

  // At most one rescan per second, and only when the page added inputs, iframes or custom elements
  // (or changed an input's type/autocomplete/hidden). Class or style changes alone never rescan.
  const scheduleScan = Scan.createThrottle(scan, { intervalMs: 1000, delayMs: 100 });

  new MutationObserver((mutations) => {
    const r = Scan.classifyMutations(mutations);
    if (r.custom) customElements = true;
    if (r.rescan) scheduleScan();
  }).observe(document.documentElement, { childList: true, subtree: true, attributes: true, attributeFilter: [...Scan.FIELD_ATTRIBUTES] });

  document.addEventListener('focusin', (e) => {
    const el = e.composedPath ? e.composedPath()[0] : e.target;
    if (!(el instanceof HTMLInputElement)) return;
    if (!currentTarget || (anchorOf(currentTarget) !== el && !(currentTarget.kind === 'split' && currentTarget.els.includes(el)))) scan();
    if (currentTarget) {
      chrome.runtime.sendMessage({ type: 'get-codes' }).then((r) => onCodes(r, null)).catch(() => {});
      return;
    }
    // Kein erkanntes Code-Feld, aber ganz frischer Code (< 3 Min.): trotzdem anbieten
    chrome.runtime.sendMessage({ type: 'get-codes' }).then((r) => {
      if (!r) return;
      codes = r.codes || [];
      if (r.topHost) topHost = r.topHost;
      const fresh = usable().filter((c) => Date.now() - c.receivedAt < 3 * 60 * 1000);
      if (fresh.length && FIELD_TYPES.has((el.getAttribute('type') || '').toLowerCase()) && !NOT_OTP.test(attrText(el)) && !el.value) {
        showBar({ kind: 'single', el }, fresh);
      }
    }).catch(() => {});
  }, true);

  document.addEventListener('focusout', () => setTimeout(() => {
    const a = document.activeElement;
    if (bar && a !== barFor && !(currentTarget && currentTarget.kind === 'split' && currentTarget.els.includes(a))) hideBar();
  }, 150), true);

  addEventListener('scroll', () => barFor && bar && bar.host.style.display !== 'none' && positionBar(barFor), true);
  addEventListener('resize', () => barFor && bar && bar.host.style.display !== 'none' && positionBar(barFor));

  chrome.runtime.onMessage.addListener((msg) => {
    if (msg.type === 'codes') onCodes(msg, msg.newCodeId);
  });

  customElements = Scan.hasCustomElements(document.documentElement);
  scan();
})();
