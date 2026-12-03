'use strict';

const { extractCode } = require('./extract');
const { resolveOrigin, registrable } = require('./services');
const { senderVerified } = require('./mailauth');

/**
 * Gemeinsamer Weg für alle Quellen: Nachricht -> Code + Herkunft -> Speicher.
 * @param {import('./store').CodeStore} store
 * @param {{source:'sms'|'gmail'|'outlook', from:string, fromName?:string, subject?:string,
 *          text:string, receivedAt?:number, id?:string, authResults?:string[], spam?:boolean}} msg
 */
function ingest(store, msg, log = console) {
  const fullText = [msg.subject, msg.text].filter(Boolean).join('\n');
  const found = extractCode(fullText);
  if (!found) return null;

  const origin = resolveOrigin({
    source: msg.source,
    from: msg.from,
    fromName: msg.fromName,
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
  const autoSubmit = trusted && !(origin.service && origin.service.noAuto) && !paymentContext;

  const item = store.add({
    code: found.code,
    source: msg.source,
    from: msg.fromName ? `${msg.fromName} <${msg.from}>` : msg.from,
    service: origin.service,
    domains,
    autoSubmit,
    confidence: found.confidence,
    receivedAt: msg.receivedAt,
    preview: (msg.subject || msg.text || '').replace(/\s+/g, ' ').slice(0, 80),
    dedupeKey: msg.id ? `${msg.source}|${msg.id}` : undefined,
  });
  if (item) {
    log.info?.(
      `[code] ${item.source} ${item.serviceName || item.from} -> ${'*'.repeat(item.code.length)} (domains: ${item.domains.join(', ') || '–'}, auto: ${item.autoSubmit ? 'ja' : 'nein'})`
    );
  }
  return item;
}

module.exports = { ingest };
