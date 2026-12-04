'use strict';

// Gmail reads only header fields and text parts (gmail-body.js). These tests check, with a fake imapflow client,
// that the message handed to ingest is the same as when the whole message was fetched and parsed, and that
// spam, sent/draft skipping and the catch-up after start behave as before.

const test = require('node:test');
const assert = require('node:assert/strict');
const { simpleParser } = require('mailparser');
const { FakeGmail } = require('../bench/fake-imap');
const { META_QUERY, ROOT_HEADERS, WHOLE_BELOW, PART_CAP, HTML_PART_CAP, planBody, buildSource, readMail } = require('../src/sources/gmail-body');
const { startGmail } = require('../src/sources/gmail');
const { t } = require('../src/i18n');

// ------------------------------------------------------------------------------------------------- fixtures

// Fixtures are byte strings (one char per byte, read back with latin1); u8() writes text as its UTF-8 bytes
const crlf = (s) => s.replace(/\r?\n/g, '\r\n');
const u8 = (s) => Buffer.from(s, 'utf8').toString('latin1');
const b64 = (buf, width = 76) => buf.toString('base64').replace(new RegExp(`.{1,${width}}`, 'g'), '$&\r\n');
const qp = (s) =>
  // short lines only, so no soft line breaks are needed; still encodes =, non-ASCII and trailing spaces
  [...Buffer.from(s, 'utf8')].map((b) => (b === 0x0a || (b >= 0x20 && b < 0x7f && b !== 0x3d) ? String.fromCharCode(b) : `=${b.toString(16).toUpperCase().padStart(2, '0')}`)).join('');

const HEAD = `Delivered-To: me@gmail.com
Received: by 2002:a05:6000:1:b0:1 with SMTP id x; Fri, 4 Dec 2026 07:00:00 -0800 (PST)
Authentication-Results: mx.google.com;
       dkim=pass header.i=@accounts.example.com header.s=s1 header.b=abc;
       spf=pass (google.com: domain of noreply@accounts.example.com designates 1.2.3.4 as permitted sender) smtp.mailfrom=noreply@accounts.example.com;
       dmarc=pass (p=REJECT sp=REJECT dis=NONE) header.from=example.com
Received: from mail.example.com (mail.example.com [1.2.3.4]) by mx.google.com
Authentication-Results: spoofed.example; dmarc=pass header.from=evil.example
DKIM-Signature: v=1; a=rsa-sha256; d=accounts.example.com; s=s1; b=abc
From: =?UTF-8?Q?Beispiel_Konto_=C3=9Cberpr=C3=BCfung?= <noreply@accounts.example.com>
To: me@gmail.com
Subject: =?UTF-8?B?RGVpbiBCZXN0w6R0aWd1bmdzY29kZQ==?=
Date: Fri, 04 Dec 2026 15:59:58 +0000
Message-ID: <abc@example.com>
MIME-Version: 1.0
`;

const HTML = '<html><body><p>Hallo,</p><p>dein Bestätigungscode lautet <b>482913</b>.</p><p>Gültig für 10 Minuten.</p><img src="cid:logo"></body></html>';
const PLAIN = 'Hallo,\n\ndein Bestätigungscode lautet 482913.\nGültig für 10 Minuten.\n';

const alternative = (b) => `Content-Type: multipart/alternative; boundary="${b}"

--${b}
Content-Type: text/plain; charset="UTF-8"
Content-Transfer-Encoding: quoted-printable

${qp(PLAIN)}
--${b}
Content-Type: text/html; charset="UTF-8"
Content-Transfer-Encoding: quoted-printable

${qp(HTML)}
--${b}--
`;

function pdf(bytes) {
  // deterministic, incompressible-looking content
  const buf = Buffer.alloc(bytes);
  let x = 12345;
  for (let i = 0; i < bytes; i++) {
    x = (x * 1103515245 + 12345) >>> 0;
    buf[i] = x >>> 24;
  }
  return buf;
}

const FIXTURES = {
  'multipart/alternative, quoted-printable': crlf(HEAD + alternative('alt-1')),

  'multipart/mixed with a 5 MB attachment': crlf(`${HEAD}Content-Type: multipart/mixed; boundary="mix-1"

This is a multi-part message in MIME format.

--mix-1
${alternative('alt-2')}
--mix-1
Content-Type: application/pdf; name="rechnung.pdf"
Content-Disposition: attachment; filename="rechnung.pdf"
Content-Transfer-Encoding: base64

`) + b64(pdf(5 * 1024 * 1024)) + '\r\n--mix-1--\r\n',

  'base64 text/plain, single part': crlf(`${HEAD}Content-Type: text/plain; charset=utf-8
Content-Transfer-Encoding: base64

`) + b64(Buffer.from(PLAIN)),

  'ISO-8859-1 quoted-printable': crlf(`${HEAD}Content-Type: text/plain; charset=ISO-8859-1
Content-Transfer-Encoding: quoted-printable

Ihr Best=E4tigungscode: 739104
Gr=FC=DFe
`),

  'windows-1252 base64 html in multipart/alternative': crlf(`${HEAD}Content-Type: multipart/alternative; boundary="alt-3"

--alt-3
Content-Type: text/html; charset=windows-1252
Content-Transfer-Encoding: base64

`) + b64(Buffer.from('<p>Ihr Best\xe4tigungscode \x96 <b>551203</b> \x80</p>', 'latin1')) + '\r\n--alt-3--\r\n',

  'Shift_JIS and KOI8-R parts': crlf(`${HEAD}Content-Type: multipart/mixed; boundary="mix-2"

--mix-2
Content-Type: text/plain; charset=Shift_JIS
Content-Transfer-Encoding: base64

`) + b64(Buffer.from([0x83, 0x52, 0x81, 0x5b, 0x83, 0x68, 0x3a, 0x20, 0x33, 0x31, 0x34, 0x31, 0x35, 0x39])) + crlf(`
--mix-2
Content-Type: text/plain; charset=koi8-r
Content-Transfer-Encoding: 8bit

`) + Buffer.from([0xeb, 0xcf, 0xc4, 0x3a, 0x20, 0x32, 0x37, 0x31, 0x38, 0x32, 0x38]).toString('latin1') + '\r\n--mix-2--\r\n',

  'HTML only, single part': crlf(`${HEAD}Content-Type: text/html; charset=utf-8
Content-Transfer-Encoding: quoted-printable

${qp(HTML)}
`),

  'HTML only inside multipart/mixed with an image': crlf(`${HEAD}Content-Type: multipart/mixed; boundary="mix-3"

--mix-3
Content-Type: multipart/alternative; boundary="alt-4"

--alt-4
Content-Type: text/html; charset=utf-8

${u8(HTML)}
--alt-4--

--mix-3
Content-Type: image/png
Content-Transfer-Encoding: base64

`) + b64(pdf(4000)) + '\r\n--mix-3--\r\n',

  'multipart/related html with an inline image': crlf(`${HEAD}Content-Type: multipart/related; boundary="rel-1"; type="text/html"

--rel-1
Content-Type: text/html; charset=utf-8

${u8(HTML)}
--rel-1
Content-Type: image/png
Content-ID: <logo>
Content-Disposition: inline; filename="logo.png"
Content-Transfer-Encoding: base64

`) + b64(pdf(20000)) + '\r\n--rel-1--\r\n',

  'text attachments next to the body': crlf(`${HEAD}Content-Type: multipart/mixed; boundary="mix-4"

--mix-4
Content-Type: text/plain; charset=utf-8

Code: 604311
--mix-4
Content-Type: text/plain; charset=utf-8
Content-Disposition: attachment; filename="log.txt"

Order 99887766 code 123123
--mix-4
Content-Type: text/plain; charset=utf-8; name="named.txt"

Kundennummer 55443322
--mix-4
Content-Type: text/html; charset=utf-8
Content-Disposition: inline

<p>Footer 2026</p>
--mix-4--
`),

  // delsp=yes: the space before a soft line break is removed, so "ist  " keeps one
  'format=flowed with delsp':
    crlf(`${HEAD}Content-Type: text/plain; charset=utf-8; format=flowed; delsp=yes\n\n`) +
    u8('Dein Code für die Anmeldung ist  \r\n908172. Er gilt 10 Min \r\nuten.\r\n'),

  'inline embedded message (forwarded)': crlf(`${HEAD}Content-Type: multipart/mixed; boundary="mix-5"

--mix-5
Content-Type: text/plain; charset=utf-8

Weitergeleitet:
--mix-5
Content-Type: message/rfc822
Content-Disposition: inline

From: Shop <shop@example.org>
Subject: Ihr Code
Date: Thu, 03 Dec 2026 10:00:00 +0000
Content-Type: multipart/alternative; boundary="inner-1"

--inner-1
Content-Type: text/plain; charset=utf-8

Code 445566
--inner-1
Content-Type: text/html; charset=utf-8

<p>Code <b>445566</b></p>
--inner-1--
--mix-5
Content-Type: message/rfc822
Content-Disposition: inline

From: Other <other@example.org>
Subject: Single
Content-Type: text/plain; charset=utf-8

Single part 112233
--mix-5
Content-Type: message/rfc822
Content-Disposition: attachment; filename="old.eml"

From: Hidden <hidden@example.org>
Subject: Hidden

Hidden 999999
--mix-5--
`),

  'delivery status report': crlf(`${HEAD}Content-Type: multipart/report; report-type=delivery-status; boundary="rep-1"

--rep-1
Content-Type: text/plain; charset=utf-8

Delivery failed.
--rep-1
Content-Type: message/delivery-status

Reporting-MTA: dns; mx.example.com
Final-Recipient: rfc822; someone@example.com
Status: 5.1.1
--rep-1--
`),

  'empty text/plain next to HTML': crlf(`${HEAD}Content-Type: multipart/alternative; boundary="alt-5"

--alt-5
Content-Type: text/plain; charset=utf-8
Content-Transfer-Encoding: quoted-printable

=
--alt-5
Content-Type: text/html; charset=utf-8
Content-Transfer-Encoding: quoted-printable

${qp(HTML)}
--alt-5--
`),

  'attachment only': crlf(`${HEAD}Content-Type: multipart/mixed; boundary="mix-6"

--mix-6
Content-Type: application/zip; name="a.zip"
Content-Transfer-Encoding: base64

`) + b64(pdf(3000)) + '\r\n--mix-6--\r\n',

  'unencoded UTF-8 subject, no MIME headers': Buffer.from(
    crlf('From: Bank <alerts@bank.example>\nSubject: Ihr Bestätigungscode 220044\nAuthentication-Results: mx.google.com; dmarc=fail header.from=bank.example\n\nCode 220044\n'),
    'utf8'
  ).toString('latin1'),
};

/** What handle() in gmail.js makes of a parsed mail (everything but the id, spam flag and receivedAt). */
function fieldsOf(mail) {
  const fromAddr = mail.from && mail.from.value && mail.from.value[0];
  let text = mail.text || '';
  if (!text && mail.html) text = require('html-to-text').convert(mail.html, { wordwrap: false });
  return {
    from: fromAddr ? fromAddr.address : '',
    fromName: fromAddr ? fromAddr.name : '',
    subject: mail.subject || '',
    text,
    authResults: [].concat(mail.headers.get('authentication-results') || []).map(String),
    date: mail.date ? mail.date.getTime() : null,
  };
}

/** The old way: the whole message source through simpleParser. */
const read = async (source) => fieldsOf(await simpleParser(source, { skipImageLinks: true, skipTextToHtml: true }));

async function openAll(server) {
  const client = new server.ImapFlow({});
  await client.connect();
  await client.mailboxOpen('[Gmail]/All Mail');
  return client;
}

/**
 * Reads a message the way gmail.js does: META_QUERY row, then readMail(). partByPart: skip the shortcut for small
 * messages (whole source in the first FETCH), so every fixture goes through the header + text-part path.
 */
async function fetchLikeGmail(server, raw, { partByPart = true } = {}) {
  const uid = server.add('\\All', raw);
  const client = await openAll(server);
  server.resetCounters();
  const query = partByPart ? { ...META_QUERY, source: false } : META_QUERY;
  const [row] = await client.fetchAll([uid], query, { uid: true });
  const mail = fieldsOf(await readMail(client, row, partByPart ? { wholeBelow: 0 } : {}));
  return { row, mail, bytes: server.bytesSent, fetches: server.fetches };
}

const toBuf = (raw) => Buffer.from(raw, 'latin1');
const fetchedKeys = (f) => f.query.bodyParts.map((p) => (typeof p === 'string' ? p : p.key)).sort();

for (const [name, raw] of Object.entries(FIXTURES)) {
  test(`gmail body: same message as the whole source - ${name}`, async () => {
    const { mail } = await fetchLikeGmail(new FakeGmail(), toBuf(raw));
    assert.deepEqual(mail, await read(toBuf(raw)));
  });
}

test('gmail body: the fixtures cover what they claim (codes, charsets, embedded meta)', async () => {
  const text = async (name) => (await read(toBuf(FIXTURES[name]))).text;
  assert.match(await text('ISO-8859-1 quoted-printable'), /Bestätigungscode: 739104\nGrüße/);
  assert.match(await text('windows-1252 base64 html in multipart/alternative'), /Bestätigungscode – 551203 €/);
  assert.match(await text('Shift_JIS and KOI8-R parts'), /コード: 314159[\s\S]*Код: 271828/);
  assert.match(await text('format=flowed with delsp'), /ist 908172\. Er gilt 10 Minuten\./);
  const fwd = await text('inline embedded message (forwarded)');
  assert.match(fwd, /Subject: Ihr Code[\s\S]*Code 445566[\s\S]*Single part 112233/);
  assert.doesNotMatch(fwd, /Hidden 999999/);
  const att = await text('text attachments next to the body');
  // a text part with a name but no disposition still counts as body text for mailparser, an attachment does not
  assert.equal(att, 'Code: 604311\nKundennummer 55443322\nFooter 2026');
  assert.match(await text('HTML only, single part'), /482913/);
  assert.equal(await text('HTML only inside multipart/mixed with an image'), 'Hallo,\n\ndein Bestätigungscode lautet 482913.\n\nGültig für 10 Minuten.\n\n[cid:logo]');
  assert.match(await text('empty text/plain next to HTML'), /482913/);
  const auth = (await read(toBuf(FIXTURES['multipart/alternative, quoted-printable']))).authResults;
  assert.equal(auth.length, 2);
  assert.match(auth[0], /^mx\.google\.com;/); // topmost first
});

test('gmail body: a small mail comes whole with the first FETCH, as before', async () => {
  const raw = toBuf(FIXTURES['multipart/alternative, quoted-printable']);
  assert.ok(raw.length < WHOLE_BELOW);
  const { mail, fetches } = await fetchLikeGmail(new FakeGmail(), raw, { partByPart: false });
  assert.equal(fetches.length, 1);
  assert.equal(fetches[0].query.source.maxLength, WHOLE_BELOW);
  assert.deepEqual(mail, await read(raw));
});

test('gmail body: a 5 MB attachment is never fetched, nor the HTML twin of the text part', async () => {
  const raw = toBuf(FIXTURES['multipart/mixed with a 5 MB attachment']);
  const { bytes, fetches, mail } = await fetchLikeGmail(new FakeGmail(), raw, { partByPart: false });
  assert.ok(raw.length > 5 * 1024 * 1024);
  assert.ok(bytes < WHOLE_BELOW + 4 * 1024, `fetched ${bytes} bytes`);
  assert.equal(fetches.length, 2);
  assert.equal(fetches[0].query.source.maxLength, WHOLE_BELOW);
  assert.ok(!fetches[1].query.source, 'no whole-message fetch');
  assert.deepEqual(fetches[1].query.headers, ROOT_HEADERS);
  assert.deepEqual(fetchedKeys(fetches[1]), ['1.1', '1.1.MIME']);
  assert.deepEqual(mail, await read(raw));
});

test('gmail body: the HTML alternative is loaded when the text/plain part is empty', async () => {
  const { fetches, mail } = await fetchLikeGmail(new FakeGmail(), toBuf(FIXTURES['empty text/plain next to HTML']));
  assert.equal(fetches.length, 3);
  assert.deepEqual(fetchedKeys(fetches[1]), ['1', '1.MIME']);
  assert.deepEqual(fetchedKeys(fetches[2]), ['1', '1.MIME', '2', '2.MIME']);
  assert.match(mail.text, /482913/);
});

test('gmail body: no part is fetched when the mail has no text part', async () => {
  const { fetches, mail } = await fetchLikeGmail(new FakeGmail(), toBuf(FIXTURES['attachment only']));
  assert.equal(fetches.length, 2); // the header fields still
  assert.deepEqual(fetches[1].query.bodyParts, []);
  assert.equal(mail.text, '');
  assert.equal(mail.subject, 'Dein Bestätigungscode');
});

test('gmail body: each text part is capped, the code at the top is still found', async () => {
  const filler = Array.from({ length: 30000 }, (_, i) => `Zeile ${i} mit etwas Text, Bestellung ${100000 + i}.`).join('\n');
  const raw = toBuf(crlf(`${HEAD}Content-Type: multipart/mixed; boundary="big-1"

--big-1
Content-Type: text/plain; charset=utf-8

${u8('Dein Bestätigungscode: 873421')}
${filler}
--big-1
Content-Type: text/html; charset=utf-8
Content-Disposition: inline

<p>${filler}</p>
--big-1--
`));
  const { mail, bytes } = await fetchLikeGmail(new FakeGmail(), raw, { partByPart: false });
  assert.ok(raw.length > 2 * 1024 * 1024);
  assert.ok(bytes <= WHOLE_BELOW + PART_CAP + HTML_PART_CAP + 4096, `fetched ${bytes} bytes`);
  assert.match(mail.text, /^Dein Bestätigungscode: 873421\nZeile 0 /);
  const full = await read(raw);
  assert.ok(full.text.startsWith(mail.text.split('\n').slice(0, 1000).join('\n')));
});

test('gmail body: an HTML part is capped lower than a text part, the code at the top is still found', async () => {
  assert.ok(HTML_PART_CAP < PART_CAP);
  const filler = '<p>Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor.</p>\n'.repeat(36000);
  const single = toBuf(crlf(`${HEAD}Content-Type: text/html; charset=utf-8\n\n<p>${u8('Dein Bestätigungscode')}: <b>482913</b>.</p>\n${filler}`));
  const { mail, bytes, fetches } = await fetchLikeGmail(new FakeGmail(), single, { partByPart: false });
  assert.ok(single.length > 3 * 1024 * 1024);
  assert.deepEqual(fetches[1].query.bodyParts, [{ key: 'TEXT', maxLength: HTML_PART_CAP }]);
  assert.ok(bytes <= WHOLE_BELOW + HTML_PART_CAP + 4096, `fetched ${bytes} bytes`);
  assert.match(mail.text, /^Dein Bestätigungscode: 482913\.\n/);
  const full = await read(single);
  assert.ok(full.text.startsWith(mail.text.split('\n').slice(0, 500).join('\n')));

  // Next to a text/plain part the caps stay per type
  const plan = planBody({
    type: 'multipart/mixed',
    childNodes: [
      { part: '1', type: 'text/plain', size: 10 },
      { part: '2', type: 'text/html', size: 10, disposition: 'inline' },
    ],
  });
  assert.deepEqual(
    plan.items.filter((i) => typeof i !== 'string'),
    [
      { key: '1', maxLength: PART_CAP },
      { key: '2', maxLength: HTML_PART_CAP },
    ]
  );
});

test('gmail body: works when the server answers .MIME sections with nothing', async () => {
  const server = new FakeGmail();
  const raw = toBuf(FIXTURES['ISO-8859-1 quoted-printable'].replace('text/plain', 'multipart/mixed; boundary="m"').replace('\r\n\r\nIhr', '\r\n\r\n--m\r\nContent-Type: text/plain; charset=ISO-8859-1\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nIhr') + '--m--\r\n');
  const uid = server.add('\\All', raw);
  const client = await openAll(server);
  const [row] = await client.fetchAll([uid], META_QUERY, { uid: true });
  const plan = planBody(row.bodyStructure);
  const r = await client.fetchOne(String(uid), { uid: true, headers: ROOT_HEADERS, bodyParts: plan.items }, { uid: true });
  for (const k of [...r.bodyParts.keys()]) if (k.endsWith('.mime')) r.bodyParts.delete(k);
  const rebuilt = buildSource(r.headers, plan, r.bodyParts);
  assert.match((await read(rebuilt)).text, /Bestätigungscode: 739104\nGrüße/);
  assert.deepEqual(await read(rebuilt), await read(raw));
});

test('gmail body: without a BODYSTRUCTURE the start of the raw message is read', async () => {
  const server = new FakeGmail();
  const raw = toBuf(FIXTURES['multipart/alternative, quoted-printable']);
  const uid = server.add('\\All', raw);
  const client = await openAll(server);
  const mail = fieldsOf(await readMail(client, { uid }));
  assert.deepEqual(mail, await read(raw));
  assert.ok(server.fetches.at(-1).query.source.maxLength > 0);
});

// ----------------------------------------------------------------------------------------- watchFolder (fake)

const quiet = { info() {}, warn() {}, error() {} };

async function waitFor(check, ms = 3000) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    const v = check();
    if (v) return v;
    await new Promise((r) => setTimeout(r, 5));
  }
  throw new Error('timed out');
}

function run(server) {
  const got = [];
  const gmail = startGmail({ user: 'me@gmail.com', appPassword: 'abcd efgh ijkl mnop', onMessage: (m) => got.push(m), log: quiet, ImapClient: server.ImapFlow });
  const idle = () => gmail.status().every((s) => s.state === t('state.idle'));
  return { gmail, got, ready: waitFor(idle) };
}

const codeMail = (code, extra = '') => crlf(`${HEAD}${extra}Content-Type: text/plain; charset=utf-8\n\nDein Code: ${code}\n`);

test('gmail: catch-up after start reads the last 10 minutes, skips sent mail and drafts', async () => {
  const server = new FakeGmail();
  const now = Date.now();
  server.add('\\All', codeMail('111111'), { internalDate: new Date(now - 20 * 60 * 1000) }); // too old
  server.add('\\All', codeMail('222222'), { internalDate: new Date(now - 60 * 1000) });
  server.add('\\All', codeMail('333333'), { labels: ['\\Sent'], internalDate: new Date(now - 30 * 1000) });
  server.add('\\All', codeMail('444444'), { labels: ['\\Draft'], internalDate: new Date(now - 30 * 1000) });
  server.add('\\Junk', codeMail('555555'), { labels: [], internalDate: new Date(now - 5 * 1000) });
  const { gmail, got, ready } = run(server);
  try {
    await ready;
    await waitFor(() => got.length >= 2);
    const byText = Object.fromEntries(got.map((m) => [m.text.trim(), m]));
    assert.deepEqual(Object.keys(byText).sort(), ['Dein Code: 222222', 'Dein Code: 555555']);
    const inbox = byText['Dein Code: 222222'];
    assert.equal(inbox.id, '7:2:\\All');
    assert.equal(inbox.spam, false);
    assert.equal(inbox.source, 'gmail');
    assert.equal(inbox.from, 'noreply@accounts.example.com');
    assert.equal(inbox.fromName, 'Beispiel Konto Überprüfung');
    assert.equal(inbox.subject, 'Dein Bestätigungscode');
    assert.equal(inbox.receivedAt, now - 60 * 1000);
    assert.equal(inbox.authResults.length, 2);
    assert.match(inbox.authResults[0], /^mx\.google\.com;[\s\S]*dmarc=pass/);
    assert.match(inbox.authResults[1], /^spoofed\.example;/);
    const spam = byText['Dein Code: 555555'];
    assert.equal(spam.spam, true);
    assert.equal(spam.id, '7:1:\\Junk');
  } finally {
    gmail.stop();
  }
});

test('gmail: new mail during IDLE is read once, sent mail, drafts and attachments are not fetched', async () => {
  const server = new FakeGmail();
  server.add('\\All', codeMail('000001'), { internalDate: new Date(Date.now() - 3600 * 1000) });
  const { gmail, got, ready } = run(server);
  try {
    await ready;
    assert.equal(got.length, 0);
    server.resetCounters();
    server.deliver('\\All', codeMail('777777'), { labels: ['\\Sent'] });
    server.deliver('\\All', codeMail('888888'), { labels: ['\\Draft'] });
    server.deliver('\\All', toBuf(FIXTURES['multipart/mixed with a 5 MB attachment']));
    await waitFor(() => got.length >= 1);
    assert.equal(got.length, 1);
    assert.equal(got[0].id, '7:4:\\All');
    assert.match(got[0].text, /dein Bestätigungscode lautet 482913/);
    assert.ok(server.bytesSent < WHOLE_BELOW + 16 * 1024, `fetched ${server.bytesSent} bytes`);
    // Sent mail and drafts get no second fetch
    const bodyFetches = server.fetches.filter((f) => f.query.bodyParts);
    assert.deepEqual(bodyFetches.map((f) => f.range), ['4']);

    // A nudge without new mail is handed on nothing and loads nothing ("n:*" would match the newest mail again)
    gmail.nudge();
    server.deliver('\\Junk', codeMail('999999'), { labels: [] });
    await waitFor(() => got.length >= 2);
    server.resetCounters();
    gmail.nudge();
    await new Promise((r) => setTimeout(r, 50));
    assert.equal(got.length, 2);
    assert.equal(got[1].spam, true);
    assert.equal(got[1].id, '7:1:\\Junk');
    assert.equal(server.fetches.length, 2); // one per folder
    for (const f of server.fetches) assert.match(String(f.range), /^\d+:4294967295$/);
    assert.equal(server.bytesSent, 0);
  } finally {
    gmail.stop();
  }
});

test('gmail: a large mail whose text fetch fails is read again, the mails after it too', async () => {
  const server = new FakeGmail();
  let failOnce = true;
  const orig = server.ImapFlow.prototype.fetchOne;
  server.ImapFlow.prototype.fetchOne = async function (uid, query, opts) {
    if (failOnce && query.bodyParts) {
      failOnce = false;
      throw new Error('simulated connection reset');
    }
    return orig.call(this, uid, query, opts);
  };
  const big = crlf(
    `${HEAD}Content-Type: multipart/mixed; boundary="b"\n\n--b\nContent-Type: text/plain; charset=utf-8\n\nDein Code: 482913\n` +
      `--b\nContent-Type: application/octet-stream\nContent-Transfer-Encoding: base64\n\n${'QUFB'.repeat(19).concat('\n').repeat(1500)}--b--\n`,
  );
  const { gmail, got, ready } = run(server);
  try {
    await ready;
    server.deliver('\\All', Buffer.from(big, 'latin1'));
    server.deliver('\\All', Buffer.from(codeMail('111222'), 'latin1'));
    await waitFor(() => got.length >= 2, 10_000);
    assert.deepEqual(got.map((m) => m.text.trim()), ['Dein Code: 482913', 'Dein Code: 111222']);
  } finally {
    gmail.stop();
  }
});
