'use strict';

const { registrable } = require('./services');

/**
 * Prüft, ob die Absenderdomain einer Mail echt ist (Schutz gegen gefälschte "From:"-Zeilen).
 * Maßgeblich ist der OBERSTE Authentication-Results-Header – den hat der eigene Mailanbieter
 * (Gmail/Outlook) gesetzt; tiefere Header kann ein Absender selbst hineinschreiben.
 * @param {string[]} authResults  Authentication-Results-Header, oberster zuerst
 * @param {string} fromDomain     registrierbare Domain des Absenders
 */
function senderVerified(authResults, fromDomain) {
  if (!fromDomain || !authResults || !authResults.length) return false;
  const top = String(authResults[0]).toLowerCase();
  // dmarc=pass header.from=example.com
  const dmarc = /dmarc=pass[^;]*?header\.from=([a-z0-9.-]+)/.exec(top);
  if (dmarc && registrable(dmarc[1]) === fromDomain) return true;
  // dkim=pass header.d=example.com  oder  header.i=@mail.example.com
  const re = /dkim=pass[^;]*?header\.(?:d|i)=@?([a-z0-9.-]+)/g;
  let m;
  while ((m = re.exec(top))) if (registrable(m[1]) === fromDomain) return true;
  // Microsoft schreibt bei eigenen Systemen teils nur "compauth=pass"
  if (/compauth=pass/.test(top) && /dmarc=(pass|bestguesspass)/.test(top) && top.includes(fromDomain)) return true;
  return false;
}

module.exports = { senderVerified };
