'use strict';

const { extractCode } = require('./extract');
const { resolveOrigin, registrable } = require('./services');
const { senderVerified } = require('./mailauth');
const { t } = require('./i18n');

/** For logs only: the first 2 characters of a code plus a fixed mask, so neither the code nor its length shows. */
function redactCode(code) {
  return `${String(code || '').slice(0, 2)}••••`;
}

/** The text a code is searched in: subject and body, as ingest() reads them. */
function messageText(msg) {
  return [msg.subject, msg.text].filter(Boolean).join('\n');
}

/**
 * The common path for every source: message -> code + origin -> store.
 * @param {import('./store').CodeStore} store
 * @param {{source:'sms'|'gmail'|'outlook', from:string, fromName?:string, subject?:string,
 *          text:string, receivedAt?:number, id?:string, authResults?:string[], spam?:boolean,
 *          extracted?:{text:string, found:object|null}}} msg
 *   extracted: what extractCode() returned for messageText(msg), when the source already ran it (Outlook does, to
 *   decide whether to load the headers). Used only if its text is exactly this message's text.
 */
function ingest(store, msg, log = console) {
  const fullText = messageText(msg);
  const found = msg.extracted && msg.extracted.text === fullText ? msg.extracted.found : extractCode(fullText);
  if (!found) return null;

  const origin = resolveOrigin({
    source: msg.source,
    from: msg.from,
    text: fullText,
    originDomain: found.originDomain,
  });

  // Mail: submit automatically only when the sender is genuine (DMARC/DKIM) and the mail was not in spam.
  // Otherwise the code is only offered in the suggestion bar.
  const domains = origin.domains;
  let trusted = domains.length > 0;
  if (msg.source !== 'sms') {
    const addr = String(msg.from || '').toLowerCase();
    const fromDomain = registrable(addr.split('@').pop());
    // Mail that Microsoft delivers internally (its own security mails to Outlook.com) often has no
    // Authentication-Results header at all, while mail from outside always gets one. So for Outlook, when the
    // header is missing entirely and the sender is Microsoft itself, the mail counts as genuine.
    const internalMs = msg.source === 'outlook' && !(msg.authResults || []).length && origin.service && origin.service.id === 'microsoft';
    trusted = trusted && !msg.spam && (internalMs || senderVerified(msg.authResults, fromDomain));
  }
  // Never confirm a TAN or payment approval automatically, only offer it
  // Word boundaries via lookarounds instead of \b: \b does not treat umlauts ("Überweisung") as letters
  const paymentContext = /(?<![\p{L}\p{N}])(m?tan|pushtan|überweisung|ueberweisung|zahlungsfreigabe|transaktion|transaction|payment|zahlung|auftrag)(?![\p{L}\p{N}])/iu.test(fullText);
  // Bank/payment service or TAN wording. Sent to clients as a flag, so they need no message text to tell.
  const finance = !!(origin.service && origin.service.noAuto) || paymentContext;
  const autoSubmit = trusted && !finance;

  // Of the message only code, sender and service are kept: no subject, no text, no preview of it
  const item = store.add({
    code: found.code,
    source: msg.source,
    from: msg.fromName ? `${msg.fromName} <${msg.from}>` : msg.from,
    service: origin.service,
    domains,
    autoSubmit,
    finance,
    confidence: found.confidence,
    receivedAt: msg.receivedAt,
    dedupeKey: msg.id ? `${msg.source}|${msg.id}` : undefined,
  });
  // Never log the full code, the subject or the message text
  if (item) {
    log.info?.(
      t('ingest.code', {
        source: item.source,
        sender: item.serviceName || item.from,
        code: redactCode(item.code),
        domains: item.domains.join(', ') || '-',
        auto: t(item.autoSubmit ? 'common.yes' : 'common.no'),
      })
    );
  }
  return item;
}

module.exports = { ingest, redactCode, messageText };
