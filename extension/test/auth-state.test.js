'use strict';

// Tests for the sign-in problem handling in auth.js: transient failures (offline, network errors, 5xx)
// never ask the user to sign in again; only a rejected grant (invalid_grant, a silent flow that needs the
// user) or a 401 right after a forced token refresh does. The badge is kept per provider.
// auth.js runs in a vm context with a stubbed chrome API, no browser needed.

const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const { stubI18n } = require('./i18n-stub.js');

const EXT = path.join(__dirname, '..');
const HOUR = 3600_000;

function area(initial = {}) {
  const data = structuredClone(initial);
  return {
    data,
    async get(keys) {
      const list = keys == null ? Object.keys(data) : [].concat(keys);
      const out = {};
      for (const k of list) if (k in data) out[k] = structuredClone(data[k]);
      return out;
    },
    async set(items) {
      Object.assign(data, structuredClone(items));
    },
  };
}

/**
 * Load auth.js. `webAuth(url, interactive)` answers chrome.identity.launchWebAuthFlow (return the redirect URL
 * or throw), `token(params)` answers the Microsoft token endpoint ({status, body} or throw).
 */
function load({ accounts = {}, session = area(), webAuth, token, online = true } = {}) {
  const notes = { created: [], cleared: [] };
  const badge = { text: '' };
  const chrome = {
    i18n: stubI18n('en'),
    storage: { local: area({ accounts }), session },
    identity: {
      getRedirectURL: () => 'https://ext.chromiumapp.org/',
      launchWebAuthFlow: async ({ url, interactive }) => webAuth(new URL(url), interactive),
    },
    notifications: {
      create: (id) => notes.created.push(id),
      clear: (id) => notes.cleared.push(id),
    },
    action: {
      setBadgeText: ({ text }) => (badge.text = text),
      setBadgeBackgroundColor() {},
    },
  };
  const fetch = async (url, opts) => {
    const r = await token(Object.fromEntries(new URLSearchParams(String(opts.body))));
    return { ok: r.status >= 200 && r.status < 300, status: r.status, json: async () => r.body || {} };
  };
  const ctx = {
    chrome,
    fetch,
    navigator: { onLine: online },
    console: { log() {}, warn() {}, error() {} },
    URL,
    URLSearchParams,
    TextEncoder,
    btoa,
    atob,
    escape,
    crypto: globalThis.crypto,
    CA_CONFIG: { googleWebClientId: 'google-client', microsoftClientId: 'ms-client' },
  };
  ctx.self = ctx;
  vm.createContext(ctx);
  vm.runInContext(fs.readFileSync(path.join(EXT, 'lib', 'i18n.js'), 'utf8'), ctx, { filename: 'lib/i18n.js' });
  vm.runInContext(fs.readFileSync(path.join(EXT, 'auth.js'), 'utf8'), ctx, { filename: 'auth.js' });
  return { auth: ctx.CAAuth, notes, badge, session, ctx };
}

const googleAccount = { google: { email: 'a@gmail.com' } };
const msAccount = (over = {}) => ({ microsoft: { email: 'a@outlook.com', refreshToken: 'rt', rtBornAt: Date.now() - HOUR, ...over } });

/** Silent Google flow answering with an OAuth error in the fragment */
const googleError = (error) => async (url) => `https://ext.chromiumapp.org/#error=${error}&state=${url.searchParams.get('state')}`;
const googleOk = async (url) => `https://ext.chromiumapp.org/#access_token=tok&expires_in=3600&state=${url.searchParams.get('state')}`;
const msAuthorizeError = (error) => async (url) => `https://ext.chromiumapp.org/?error=${error}&state=${url.searchParams.get('state')}`;

async function rejects(promise) {
  try {
    await promise;
  } catch (e) {
    return e;
  }
  assert.fail('expected a rejection');
}

// ------------------------------------------------------------------ transient failures

test('Google offline: transient error, no notification, no badge', async () => {
  const { auth, notes, badge } = load({
    accounts: googleAccount,
    online: false,
    webAuth: async () => {
      throw new Error('Authorization page could not be loaded.');
    },
  });
  const e = await rejects(auth.getToken('google'));
  assert.equal(e.transient, true);
  assert.notEqual(e.authNeeded, true);
  assert.deepEqual(notes.created, []);
  assert.equal(badge.text, '');
});

test('Google page could not be loaded (network error while online): no notification', async () => {
  const { auth, notes, badge } = load({
    accounts: googleAccount,
    webAuth: async () => {
      throw new Error('Authorization page could not be loaded.');
    },
  });
  const e = await rejects(auth.getToken('google'));
  assert.equal(e.transient, true);
  assert.deepEqual(notes.created, []);
  assert.equal(badge.text, '');
});

test('Google server_error / temporarily_unavailable: no notification', async () => {
  for (const err of ['server_error', 'temporarily_unavailable']) {
    const { auth, notes } = load({ accounts: googleAccount, webAuth: googleError(err) });
    const e = await rejects(auth.getToken('google'));
    assert.equal(e.transient, true, err);
    assert.deepEqual(notes.created, [], err);
  }
});

test('Microsoft token endpoint unreachable (fetch throws) and silent flow offline: no notification', async () => {
  const { auth, notes, badge } = load({
    accounts: msAccount(),
    online: false,
    token: async () => {
      throw new TypeError('Failed to fetch');
    },
    webAuth: async () => {
      throw new Error('Authorization page could not be loaded.');
    },
  });
  const e = await rejects(auth.getToken('microsoft'));
  assert.equal(e.transient, true);
  assert.deepEqual(notes.created, []);
  assert.equal(badge.text, '');
});

test('Microsoft 5xx from the token endpoint: no notification', async () => {
  const { auth, notes, badge } = load({
    accounts: msAccount(),
    token: async () => ({ status: 503, body: { error: 'temporarily_unavailable' } }),
    webAuth: async (url) => `https://ext.chromiumapp.org/?code=c1&state=${url.searchParams.get('state')}`,
  });
  const e = await rejects(auth.getToken('microsoft'));
  assert.equal(e.transient, true);
  assert.deepEqual(notes.created, []);
  assert.equal(badge.text, '');
});

test('Microsoft 500 that claims invalid_grant still counts as transient (server side)', async () => {
  const { auth, notes } = load({
    accounts: msAccount({ refreshToken: null }),
    token: async () => ({ status: 500, body: { error: 'invalid_grant' } }),
    webAuth: async (url) => `https://ext.chromiumapp.org/?code=c1&state=${url.searchParams.get('state')}`,
  });
  const e = await rejects(auth.getToken('microsoft'));
  assert.equal(e.transient, true);
  assert.deepEqual(notes.created, []);
});

// ------------------------------------------------------------------ rejected grants

test('Microsoft invalid_grant on refresh + silent flow needs the user: notification and badge', async () => {
  const { auth, notes, badge } = load({
    accounts: msAccount(),
    token: async () => ({ status: 400, body: { error: 'invalid_grant', error_description: 'AADSTS70000' } }),
    webAuth: msAuthorizeError('interaction_required'),
  });
  const e = await rejects(auth.getToken('microsoft'));
  assert.equal(e.authNeeded, true);
  assert.deepEqual(notes.created, ['reauth-microsoft']);
  assert.equal(badge.text, '!');
});

test('Microsoft invalid_grant on refresh and the silent flow times out: still a sign-in problem', async () => {
  const { auth, notes } = load({
    accounts: msAccount(),
    token: async () => ({ status: 400, body: { error: 'invalid_grant' } }),
    webAuth: async () => {
      throw new Error('Authorization page could not be loaded.');
    },
  });
  const e = await rejects(auth.getToken('microsoft'));
  assert.equal(e.authNeeded, true);
  assert.deepEqual(notes.created, ['reauth-microsoft']);
});

test('Google login_required in the silent flow: notification (once) and badge', async () => {
  const { auth, notes, badge } = load({ accounts: googleAccount, webAuth: googleError('login_required') });
  assert.equal((await rejects(auth.getToken('google'))).authNeeded, true);
  assert.equal((await rejects(auth.getToken('google'))).authNeeded, true);
  assert.deepEqual(notes.created, ['reauth-google']); // flagged already: no second notification
  assert.equal(badge.text, '!');
});

test('Chrome "User interaction required." in the silent flow is a sign-in problem', async () => {
  const { auth, notes } = load({
    accounts: googleAccount,
    webAuth: async () => {
      throw new Error('User interaction required.');
    },
  });
  assert.equal((await rejects(auth.getToken('google'))).authNeeded, true);
  assert.deepEqual(notes.created, ['reauth-google']);
});

test('maintain(): a failed renewal only notifies for a rejected grant', async () => {
  const old = { rtBornAt: Date.now() - 21 * HOUR };
  const offline = load({
    accounts: msAccount(old),
    webAuth: async () => {
      throw new Error('Authorization page could not be loaded.');
    },
  });
  await offline.auth.maintain();
  assert.deepEqual(offline.notes.created, []);

  const gone = load({ accounts: msAccount(old), webAuth: msAuthorizeError('login_required') });
  await gone.auth.maintain();
  assert.deepEqual(gone.notes.created, ['reauth-microsoft']);
});

// ------------------------------------------------------------------ 401 after a forced refresh

test('401: the first one forces a refresh silently, a second one right after notifies', async () => {
  const { auth, notes, badge, session } = load({ accounts: googleAccount, webAuth: googleOk });
  session.data.tokens = { google: { token: 'old', exp: Date.now() + HOUR } };

  assert.equal(await auth.unauthorized('google'), false);
  assert.deepEqual(notes.created, []);
  assert.equal(badge.text, '');
  assert.equal(session.data.tokens.google, undefined); // token dropped -> next getToken refreshes
  assert.equal(await auth.getToken('google'), 'tok');

  assert.equal(await auth.unauthorized('google'), true); // still 401 with the fresh token
  assert.deepEqual(notes.created, ['reauth-google']);
  assert.equal(badge.text, '!');
});

test('401 followed by a working call: the forced-refresh mark is forgotten', async () => {
  const { auth, notes } = load({ accounts: googleAccount, webAuth: googleOk });
  assert.equal(await auth.unauthorized('google'), false);
  await auth.healthy('google');
  assert.equal(await auth.unauthorized('google'), false); // a new first 401, not a second one
  assert.deepEqual(notes.created, []);
});

test('the forced-refresh mark survives a service-worker restart (kept in storage.session)', async () => {
  const session = area();
  const first = load({ accounts: googleAccount, session, webAuth: googleOk });
  assert.equal(await first.auth.unauthorized('google'), false);
  const second = load({ accounts: googleAccount, session, webAuth: googleOk });
  assert.equal(await second.auth.unauthorized('google'), true);
  assert.deepEqual(second.notes.created, ['reauth-google']);
});

// ------------------------------------------------------------------ badge per provider

test('badge is cleared per provider and stays while the other provider still has a problem', async () => {
  const { auth, notes, badge } = load({
    accounts: { ...googleAccount, ...msAccount() },
    token: async () => ({ status: 400, body: { error: 'invalid_grant' } }),
    webAuth: async (url) =>
      url.hostname === 'accounts.google.com'
        ? googleError('login_required')(url)
        : msAuthorizeError('interaction_required')(url),
  });
  await rejects(auth.getToken('google'));
  await rejects(auth.getToken('microsoft'));
  assert.deepEqual(notes.created.sort(), ['reauth-google', 'reauth-microsoft']);
  assert.equal(badge.text, '!');

  await auth.healthy('google'); // Gmail works again
  assert.ok(notes.cleared.includes('reauth-google'));
  assert.ok(!notes.cleared.includes('reauth-microsoft'));
  assert.equal(badge.text, '!'); // Outlook still needs the user

  await auth.signOut('microsoft');
  assert.ok(notes.cleared.includes('reauth-microsoft'));
  assert.equal(badge.text, '');
});

test('the badge state survives a service-worker restart', async () => {
  const session = area();
  const first = load({ accounts: { ...googleAccount, ...msAccount() }, session, webAuth: googleError('login_required') });
  await rejects(first.auth.getToken('google'));
  const ms = load({ accounts: msAccount(), session, token: async () => ({ status: 400, body: { error: 'invalid_grant' } }), webAuth: msAuthorizeError('login_required') });
  await rejects(ms.auth.getToken('microsoft'));

  const restarted = load({ accounts: { ...googleAccount, ...msAccount() }, session, webAuth: googleOk });
  await restarted.auth.healthy('microsoft');
  assert.equal(restarted.badge.text, '!'); // Google is still flagged from before the restart
  await restarted.auth.healthy('google');
  assert.equal(restarted.badge.text, '');
});

test('healthy() without any problem writes nothing', async () => {
  const { auth, notes, session } = load({ accounts: googleAccount, webAuth: googleOk });
  await auth.healthy('google');
  assert.deepEqual(notes.cleared, []);
  assert.equal('authState' in session.data, false);
});
