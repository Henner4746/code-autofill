'use strict';

// Child process of bench.js: runs src/sources/gmail.js of <root> against the fake Gmail server (fake-imap.js) and
// measures one kind of mail. Usage: node --expose-gc gmail.js <root> <scenario> <count>
// Prints one JSON line: per-mail wall time, CPU time, bytes the server sent, and the peak RSS increase.
//
// imapflow is replaced in the require cache, so this works for a checkout whose gmail.js cannot be given a client.

const path = require('node:path');
const { FakeGmail, parsed } = require('./fake-imap');

const [root, scenario, countArg] = process.argv.slice(2);
const count = Number(countArg) || 5;

// ------------------------------------------------------------------------------------------------- mails

function bytes(n, seed = 1) {
  const buf = Buffer.alloc(n);
  let x = seed;
  for (let i = 0; i < n; i++) {
    x = (x * 1103515245 + 12345) >>> 0;
    buf[i] = x >>> 24;
  }
  return buf;
}
const b64 = (buf) => buf.toString('base64').replace(/.{1,76}/g, '$&\r\n');
const crlf = (s) => s.replace(/\r?\n/g, '\r\n');

const HEAD = `Received: from mail.example.com by mx.google.com
Authentication-Results: mx.google.com;
       dkim=pass header.i=@accounts.example.com header.s=s1 header.b=abc;
       spf=pass smtp.mailfrom=noreply@accounts.example.com;
       dmarc=pass (p=REJECT sp=REJECT dis=NONE) header.from=example.com
DKIM-Signature: v=1; a=rsa-sha256; d=accounts.example.com; s=s1; b=${'A'.repeat(340)}
From: Example Account <noreply@accounts.example.com>
To: me@gmail.com
Subject: Your verification code
Date: Fri, 04 Dec 2026 15:59:58 +0000
Message-ID: <bench@example.com>
MIME-Version: 1.0
`;

// A typical code mail: plain text plus a styled HTML version (inline CSS, tables) of about 30 KB
const htmlBody = () => {
  const rows = Array.from({ length: 220 }, (_, i) => `<tr><td style="padding:4px 8px;font-family:Arial,sans-serif;color:#333">Zeile ${i} mit Hinweisen zum Konto und zur Sicherheit.</td></tr>`).join('\n');
  return `<html><body><table width="100%" style="max-width:600px;margin:0 auto">\n<tr><td><h1 style="font-size:20px">Your verification code</h1><p>Your verification code is <b>482913</b>.</p></td></tr>\n${rows}\n</table></body></html>`;
};
const alternative = (b) => `Content-Type: multipart/alternative; boundary="${b}"

--${b}
Content-Type: text/plain; charset=utf-8

Your verification code is 482913.
It expires in 10 minutes.
--${b}
Content-Type: text/html; charset=utf-8

${htmlBody()}
--${b}--
`;

const SCENARIOS = {
  'code mail, text + HTML (~30 KB)': () => crlf(HEAD + alternative('a1')),
  'code mail + 5 MB PDF attachment': () =>
    crlf(`${HEAD}Content-Type: multipart/mixed; boundary="m1"\n\n--m1\n${alternative('a2')}\n--m1\nContent-Type: application/pdf; name="invoice.pdf"\nContent-Disposition: attachment; filename="invoice.pdf"\nContent-Transfer-Encoding: base64\n\n`) +
    b64(bytes(5 * 1024 * 1024)) +
    '\r\n--m1--\r\n',
  'newsletter, HTML + 3 inline images (600 KB)': () =>
    crlf(`${HEAD}Content-Type: multipart/related; boundary="r1"\n\n--r1\nContent-Type: text/html; charset=utf-8\n\n${htmlBody()}\n`) +
    [1, 2, 3].map((i) => crlf(`--r1\nContent-Type: image/jpeg\nContent-ID: <img${i}>\nContent-Disposition: inline; filename="img${i}.jpg"\nContent-Transfer-Encoding: base64\n\n`) + b64(bytes(200 * 1024, i)) + '\r\n').join('') +
    '--r1--\r\n',
  'HTML-only mail, 3 MB (capped)': () =>
    crlf(`${HEAD}Content-Type: text/html; charset=utf-8\n\n<p>Your verification code is <b>482913</b>.</p>\n`) +
    '<p>Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor.</p>\r\n'.repeat(36000),
};
// A nudge (a code field opened in the browser) when nothing new has arrived; the newest mail is the 5 MB one
const NUDGE = 'nudge, no new mail (newest mail has 5 MB)';
SCENARIOS[NUDGE] = SCENARIOS['code mail + 5 MB PDF attachment'];

// ------------------------------------------------------------------------------------------------- run

async function main() {
  const server = new FakeGmail();
  const imapPath = require.resolve('imapflow', { paths: [path.join(root, 'src', 'sources')] });
  require.cache[imapPath] = { id: imapPath, filename: imapPath, loaded: true, exports: { ImapFlow: server.ImapFlow } };
  const { startGmail } = require(path.join(root, 'src', 'sources', 'gmail'));
  const { t } = require(path.join(root, 'src', 'i18n'));

  const got = [];
  let waiter = null;
  const onMessage = (m) => {
    got.push(m);
    if (waiter) waiter();
  };
  const quiet = { info() {}, warn() {}, error() {} };
  const gmail = startGmail({ user: 'me@gmail.com', appPassword: 'abcdefghijklmnop', onMessage, log: quiet });
  while (!gmail.status().every((s) => s.state === t('state.idle'))) await new Promise((r) => setTimeout(r, 2));

  const deliver = (raw) =>
    new Promise((resolve) => {
      const want = got.length + 1;
      waiter = () => got.length >= want && resolve();
      server.deliver('\\All', raw);
    });

  // Warm-up: loads mailparser, html-to-text and the code paths
  const warm = Buffer.from(SCENARIOS['code mail, text + HTML (~30 KB)'](), 'latin1');
  for (let i = 0; i < 3; i++) await deliver(warm);

  const raw = Buffer.from(SCENARIOS[scenario](), 'latin1');
  parsed(raw); // the fake server's own parsing, outside the measurement
  if (scenario === NUDGE) await deliver(raw);
  // One nudge: a NOOP and a FETCH on each of the two connections
  const nudge = async () => {
    const want = server.fetches.length + 2;
    gmail.nudge();
    while (server.fetches.length < want || server.pending) await new Promise(setImmediate);
  };
  global.gc();
  const rss0 = process.resourceUsage().maxRSS * 1024;
  const heap0 = process.memoryUsage().heapUsed;
  server.resetCounters();
  const wall = [];
  let heapPeak = 0;
  // CPU time over all mails (the clock behind cpuUsage() ticks in 15.6 ms steps on Windows)
  const c0 = process.cpuUsage();
  for (let i = 0; i < count; i++) {
    const t0 = performance.now();
    await (scenario === NUDGE ? nudge() : deliver(raw));
    wall.push(performance.now() - t0);
    heapPeak = Math.max(heapPeak, process.memoryUsage().heapUsed - heap0);
  }
  const c = process.cpuUsage(c0);
  const rssPeak = process.resourceUsage().maxRSS * 1024 - rss0;
  const text = got.at(-1).text;
  gmail.stop();
  const median = (a) => [...a].sort((x, y) => x - y)[Math.floor((a.length - 1) / 2)];
  process.stdout.write(
    JSON.stringify({
      scenario,
      unit: scenario === NUDGE ? 'nudge' : 'mail',
      mailBytes: raw.length,
      wallMs: median(wall),
      cpuMs: (c.user + c.system) / 1000 / count,
      bytesPerMail: server.bytesSent / count,
      fetchesPerMail: server.fetches.length / count,
      peakRssIncrease: Math.max(0, rssPeak),
      heapAfterMail: heapPeak,
      found: /482913/.test(text),
    }) + '\n'
  );
  setImmediate(() => process.exit(0));
}

if (require.main === module) {
  main().catch((e) => {
    console.error(e);
    process.exit(1);
  });
}

module.exports = { SCENARIOS };
