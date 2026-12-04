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
 * Gemeinsamer Weg für alle Quellen: Nachricht -> Code + Herkunft -> Speicher.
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

  // Mails: Automatisch absenden nur, wenn der Absender echt ist (DMARC/DKIM) und die Mail nicht im Spam lag.
  // Sonst erscheint der Code nur in der Vorschlagsleiste.
  const domains = origin.domains;
  let trusted = domains.length > 0;
  if (msg.source !== 'sms') {
    const addr = String(msg.from || '').toLowerCase();
    const fromDomain = registrable(addr.split('@').pop());
    // Mails, die Microsoft intern zustellt (eigene Sicherheitsmails an Outlook.com), tragen oft gar keinen
    // Authentication-Results-Header – von außen kommende Mails bekommen ihn immer. Daher: fehlt er bei
    // Outlook ganz und ist der Absender Microsoft selbst, gilt die Mail als echt.
    const internalMs = msg.source === 'outlook' && !(msg.authResults || []).length && origin.service && origin.service.id === 'microsoft';
    trusted = trusted && !msg.spam && (internalMs || senderVerified(msg.authResults, fromDomain));
  }
  // TAN / Zahlungsfreigaben nie automatisch bestätigen – nur anbieten
  // Wortgrenzen per Lookaround statt \b: \b behandelt Umlaute ("Überweisung") nicht als Buchstaben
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
