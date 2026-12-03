'use strict';

// Tests for lib/burst.js: a mail burst ends only when a code for the waiting site arrives, or on timeout.

const test = require('node:test');
const assert = require('node:assert/strict');

require('../lib/pipeline.js'); // sets globalThis.CAPipeline (registrable)
const B = require('../lib/burst.js');

test('waitingDomains: registrable domains of the waiting tabs, without duplicates or IP hosts', () => {
  assert.deepEqual(B.waitingDomains(['login.contoso.com', 'www.contoso.com', 'shop.example.co.uk', '127.0.0.1', '']), [
    'contoso.com',
    'example.co.uk',
  ]);
  assert.deepEqual(B.waitingDomains([]), []);
});

test('a code for the waiting site ends the burst (subdomains on either side count)', () => {
  const waiting = B.waitingDomains(['login.contoso.com']);
  assert.equal(B.endsBurst({ domains: ['contoso.com'] }, waiting), true);
  assert.equal(B.endsBurst({ domains: ['accounts.contoso.com'] }, waiting), true);
  assert.equal(B.endsBurst({ domains: ['other.example', 'contoso.com'] }, waiting), true);
});

test('an unrelated code does not end the burst', () => {
  const waiting = B.waitingDomains(['login.contoso.com']);
  assert.equal(B.endsBurst({ domains: ['newsletter.example'] }, waiting), false);
  assert.equal(B.endsBurst({ domains: ['contoso.com.evil.example'] }, waiting), false);
  assert.equal(B.endsBurst({ domains: [] }, waiting), false, 'a code of unknown origin keeps the burst going');
  assert.equal(B.endsBurst({}, waiting), false);
  assert.equal(B.endsBurst(null, waiting), false);
});

test('any waiting site may match when several tabs wait', () => {
  const waiting = B.waitingDomains(['login.contoso.com', 'id.example.org']);
  assert.equal(B.endsBurst({ domains: ['example.org'] }, waiting), true);
  assert.equal(B.endsBurst({ domains: ['example.net'] }, waiting), false);
});

test('without a waiting site with a registrable domain, any code ends the burst', () => {
  assert.equal(B.endsBurst({ domains: ['contoso.com'] }, B.waitingDomains(['127.0.0.1'])), true);
  assert.equal(B.endsBurst({ domains: [] }, []), true);
});

test('shouldPoll: until the timeout or until the right code was found', () => {
  const now = 1_000_000;
  assert.equal(B.shouldPoll({ until: now + 1, found: false }, now), true);
  assert.equal(B.shouldPoll({ until: now, found: false }, now), true);
  assert.equal(B.shouldPoll({ until: now - 1, found: false }, now), false, 'timed out');
  assert.equal(B.shouldPoll({ until: now + 1000, found: true }, now), false, 'right code arrived');
  assert.equal(B.shouldPoll(null, now), false);
});
