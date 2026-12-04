'use strict';

// Anmeldung bei Google und Microsoft direkt in der Erweiterung (chrome.identity.launchWebAuthFlow).
//  - Google:    Implicit Flow (Zugriffstoken ~1 h), stille Erneuerung mit prompt=none solange der
//               Browser bei Google angemeldet ist. Kein Client-Geheimnis nötig.
//  - Microsoft: Authorization Code + PKCE (Plattform "Single-page application"). Refresh-Token gilt 24 h;
//               nach ~20 h holt die Erweiterung still einen neuen (prompt=none), solange der Browser bei
//               Microsoft angemeldet ist.
// Zugriffstokens liegen nur in chrome.storage.session (Arbeitsspeicher), Konten in chrome.storage.local.

(function (root) {
  const GOOGLE_AUTH = 'https://accounts.google.com/o/oauth2/v2/auth';
  const GOOGLE_SCOPE = 'openid email https://www.googleapis.com/auth/gmail.readonly';
  const MS_BASE = 'https://login.microsoftonline.com/consumers/oauth2/v2.0';
  const MS_SCOPE = 'openid offline_access email https://graph.microsoft.com/Mail.Read';
  const MS_RT_RENEW_MS = 20 * 60 * 60 * 1000; // SPA-Refresh-Tokens laufen nach 24 h ab
  const t = (key, subs) => root.CAI18n.t(key, subs); // lib/i18n.js, loaded before this file

  class AuthNeeded extends Error {
    constructor(provider, reason) {
      super(`${t('authNeeded', provider === 'google' ? 'Google' : 'Microsoft')}${reason ? ': ' + reason : ''}`);
      this.provider = provider;
      this.authNeeded = true;
    }
  }

  // OAuth error codes that mean "the grant is gone, only the user can fix this". For Microsoft this is
  // invalid_grant from the token endpoint; the silent authorize flows of both providers answer with the
  // interaction/login/consent codes when the browser session no longer carries the grant.
  const GRANT_ERRORS = new Set([
    'invalid_grant',
    'interaction_required',
    'login_required',
    'consent_required',
    'account_selection_required',
  ]);

  /** An error of the sign-in machinery: kind 'grant' (user must sign in again) or 'transient' (retry later) */
  function authError(kind, message, extra = {}) {
    const e = new Error(message);
    e.kind = kind;
    Object.assign(e, extra);
    return e;
  }

  const offline = () => typeof navigator !== 'undefined' && navigator.onLine === false;

  /** Classify an OAuth error code from a redirect or the token endpoint */
  function oauthKind(code) {
    return GRANT_ERRORS.has(String(code || '').toLowerCase()) && !offline() ? 'grant' : 'transient';
  }

  // ---------------------------------------------------------------- Hilfen

  function b64url(bytes) {
    let s = '';
    for (const b of bytes) s += String.fromCharCode(b);
    return btoa(s).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
  }

  function randomString(n = 32) {
    return b64url(crypto.getRandomValues(new Uint8Array(n)));
  }

  async function sha256(text) {
    return new Uint8Array(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(text)));
  }

  function jwtPayload(token) {
    try {
      const p = token.split('.')[1].replace(/-/g, '+').replace(/_/g, '/');
      return JSON.parse(decodeURIComponent(escape(atob(p + '='.repeat((4 - (p.length % 4)) % 4)))));
    } catch {
      return {};
    }
  }

  async function clientId(provider) {
    const { clientIds = {} } = await chrome.storage.local.get('clientIds'); // eigene IDs aus "Erweitert"
    const cfg = root.CA_CONFIG || {};
    const builtIn = provider === 'google' ? cfg.googleWebClientId : cfg.microsoftClientId;
    return (clientIds[provider] || builtIn || '').trim();
  }

  function redirectUrl() {
    return chrome.identity.getRedirectURL(); // https://<erweiterungs-id>.chromiumapp.org/
  }

  async function getAccounts() {
    const { accounts = {} } = await chrome.storage.local.get('accounts');
    return accounts;
  }

  async function setAccount(provider, data) {
    const accounts = await getAccounts();
    if (data) accounts[provider] = { ...(accounts[provider] || {}), ...data };
    else delete accounts[provider];
    await chrome.storage.local.set({ accounts });
  }

  async function getSessionToken(provider) {
    const { tokens = {} } = await chrome.storage.session.get('tokens');
    const t = tokens[provider];
    return t && t.exp > Date.now() + 60_000 ? t.token : null;
  }

  async function setSessionToken(provider, token, expiresInSec) {
    const { tokens = {} } = await chrome.storage.session.get('tokens');
    if (token) tokens[provider] = { token, exp: Date.now() + (Number(expiresInSec) || 3600) * 1000 };
    else delete tokens[provider];
    await chrome.storage.session.set({ tokens });
  }

  async function webAuthFlow(url, interactive) {
    try {
      return await chrome.identity.launchWebAuthFlow({
        url,
        interactive,
        abortOnLoadForNonInteractive: false,
        timeoutMsForNonInteractive: 10_000,
      });
    } catch (e) {
      const message = e && e.message ? e.message : String(e);
      // Chrome reports "User interaction required." when the provider shows a login or consent page in a
      // silent flow. Anything else (page could not be loaded, timeout, offline) is treated as transient.
      const kind = !interactive && !offline() && /interaction required/i.test(message) ? 'grant' : 'transient';
      throw authError(kind, message);
    }
  }

  // ---------------------------------------------------------------- Google

  async function googleAuthorize({ interactive, loginHint, consent }) {
    const id = await clientId('google');
    if (!id) throw new Error(t('authNotConfigured', 'Google'));
    const state = randomString(16);
    const p = new URLSearchParams({
      client_id: id,
      response_type: 'token',
      redirect_uri: redirectUrl(),
      scope: GOOGLE_SCOPE,
      state,
      // No `nonce`: Google accepts it only together with an id_token and answers response_type=token plus
      // nonce with "Error 400: invalid_request" (Parameter not allowed for this message type: nonce).
      include_granted_scopes: 'true',
    });
    if (consent) p.set('prompt', 'consent select_account');
    else if (!interactive) p.set('prompt', 'none');
    if (loginHint) p.set('login_hint', loginHint);
    const result = await webAuthFlow(`${GOOGLE_AUTH}?${p}`, interactive);
    const frag = new URLSearchParams(String(result).split('#')[1] || '');
    if (frag.get('error')) throw authError(oauthKind(frag.get('error')), `Google: ${frag.get('error')}`);
    if (frag.get('state') !== state) throw new Error(t('authStateMismatch', 'Google'));
    const token = frag.get('access_token');
    if (!token) throw new Error(t('authNoToken', 'Google'));
    await setSessionToken('google', token, frag.get('expires_in'));
    return token;
  }

  // ---------------------------------------------------------------- Microsoft

  async function msTokenRequest(params) {
    const id = await clientId('microsoft');
    let res;
    try {
      res = await fetch(`${MS_BASE}/token`, {
        method: 'POST',
        headers: { 'content-type': 'application/x-www-form-urlencoded' },
        body: new URLSearchParams({ client_id: id, scope: MS_SCOPE, ...params }),
      });
    } catch (e) {
      throw authError('transient', `Microsoft: ${e && e.message ? e.message : t('authNetworkError')}`); // offline, DNS, reset
    }
    const j = await res.json().catch(() => ({}));
    if (!res.ok || !j.access_token) {
      // 5xx and anything other than a rejected grant is not the user's business
      const kind = res.status >= 500 ? 'transient' : oauthKind(j.error);
      throw authError(kind, `Microsoft: ${j.error_description || j.error || res.status}`, { status: res.status });
    }
    return j;
  }

  async function microsoftAuthorize({ interactive, loginHint }) {
    const id = await clientId('microsoft');
    if (!id) throw new Error(t('authNotConfigured', 'Microsoft'));
    const verifier = randomString(48);
    const challenge = b64url(await sha256(verifier));
    const state = randomString(16);
    const p = new URLSearchParams({
      client_id: id,
      response_type: 'code',
      response_mode: 'query',
      redirect_uri: redirectUrl(),
      scope: MS_SCOPE,
      state,
      code_challenge: challenge,
      code_challenge_method: 'S256',
      prompt: interactive ? 'select_account' : 'none',
      domain_hint: 'consumers',
    });
    if (loginHint) p.set('login_hint', loginHint);
    const result = await webAuthFlow(`${MS_BASE}/authorize?${p}`, interactive);
    const q = new URL(result).searchParams;
    if (q.get('error')) throw authError(oauthKind(q.get('error')), `Microsoft: ${q.get('error_description') || q.get('error')}`);
    if (q.get('state') !== state) throw new Error(t('authStateMismatch', 'Microsoft'));
    const j = await msTokenRequest({
      grant_type: 'authorization_code',
      code: q.get('code'),
      redirect_uri: redirectUrl(),
      code_verifier: verifier,
    });
    const claims = jwtPayload(j.id_token || '');
    const email = claims.email || claims.preferred_username || loginHint || '';
    await setAccount('microsoft', { email, refreshToken: j.refresh_token || null, rtBornAt: Date.now() });
    await setSessionToken('microsoft', j.access_token, j.expires_in);
    return j.access_token;
  }

  async function microsoftRefresh(account) {
    const j = await msTokenRequest({ grant_type: 'refresh_token', refresh_token: account.refreshToken });
    // Ein erneuertes SPA-Refresh-Token behält das ursprüngliche Ablaufdatum -> rtBornAt bleibt
    await setAccount('microsoft', { refreshToken: j.refresh_token || account.refreshToken });
    await setSessionToken('microsoft', j.access_token, j.expires_in);
    return j.access_token;
  }

  // ---------------------------------------------------------------- Anmeldeprobleme (pro Anbieter)

  // Which providers need the user to sign in again, and which got a 401 right after a forced token refresh.
  // Kept in chrome.storage.session (RAM) so a service-worker restart does not clear the other provider's badge.
  const AUTH_STATE_KEY = 'authState';
  let authState = null;
  let authQueue = Promise.resolve();

  async function loadAuthState() {
    if (!authState) {
      const stored = (await chrome.storage.session.get(AUTH_STATE_KEY))[AUTH_STATE_KEY] || {};
      authState = { problems: { ...(stored.problems || {}) }, forced: { ...(stored.forced || {}) } };
    }
    return authState;
  }

  /** Serialized read-modify-write of the auth state; `fn` returns true when something changed */
  function updateAuthState(fn) {
    const run = authQueue.then(async () => {
      const st = await loadAuthState();
      if (!fn(st)) return st;
      await chrome.storage.session.set({ [AUTH_STATE_KEY]: st });
      chrome.action.setBadgeText({ text: Object.values(st.problems).some(Boolean) ? '!' : '' });
      return st;
    });
    authQueue = run.catch(() => {});
    return run;
  }

  async function reportAuthProblem(provider) {
    let fresh = false;
    await updateAuthState((st) => {
      if (st.problems[provider]) return false;
      st.problems[provider] = true;
      fresh = true;
      return true;
    });
    if (!fresh) return; // already flagged: the badge is there, no second notification
    chrome.action.setBadgeBackgroundColor({ color: '#b00020' });
    chrome.notifications.create(`reauth-${provider}`, {
      type: 'basic',
      iconUrl: 'icons/128.png',
      title: t('reauthTitle'),
      message: t('reauthMessage', provider === 'google' ? 'Gmail' : 'Outlook'),
      priority: 1,
    });
  }

  /** Clears this provider's problem; the badge stays while the other provider still has one */
  async function clearAuthProblem(provider) {
    chrome.notifications.clear(`reauth-${provider}`);
    await updateAuthState((st) => {
      if (!st.problems[provider] && !st.forced[provider]) return false;
      delete st.problems[provider];
      delete st.forced[provider];
      return true;
    });
  }

  // ---------------------------------------------------------------- öffentliche Funktionen

  /** Interaktive Anmeldung (Knopf in den Einstellungen oder Klick auf die Benachrichtigung) */
  async function signIn(provider) {
    if (provider === 'google') {
      const token = await googleAuthorize({ interactive: true, consent: true });
      const prof = await root.CAMail.gmailProfile(root.CAMail.makeApi(token));
      await setAccount('google', { email: prof.emailAddress, historyId: prof.historyId });
    } else {
      await microsoftAuthorize({ interactive: true });
    }
    await clearAuthProblem(provider);
    return (await getAccounts())[provider];
  }

  async function signOut(provider) {
    await setAccount(provider, null);
    await setSessionToken(provider, null);
    await clearAuthProblem(provider);
  }

  /**
   * Gültiges Zugriffstoken – erneuert still.
   * Throws AuthNeeded (and notifies once) only when the grant is gone: invalid_grant, or a silent flow that
   * needs the user. Offline, network errors and 5xx throw an error with `transient: true` and notify nobody.
   */
  async function getToken(provider) {
    const account = (await getAccounts())[provider];
    if (!account) return null; // nicht angemeldet
    const cached = await getSessionToken(provider);
    if (cached) return cached;
    let refreshRejected = false;
    try {
      if (provider === 'google') return await googleAuthorize({ interactive: false, loginHint: account.email });
      const old = !account.rtBornAt || Date.now() - account.rtBornAt > MS_RT_RENEW_MS;
      if (account.refreshToken && !old) {
        try {
          return await microsoftRefresh(account);
        } catch (e) {
          refreshRejected = e.kind === 'grant'; // invalid_grant: the refresh token is dead
          /* weiter mit stiller Neu-Anmeldung */
        }
      }
      return await microsoftAuthorize({ interactive: false, loginHint: account.email });
    } catch (e) {
      if (refreshRejected || e.kind === 'grant') {
        await reportAuthProblem(provider);
        throw new AuthNeeded(provider, e.message);
      }
      throw authError('transient', e.message, { transient: true, provider });
    }
  }

  /** Vom Alarm aufgerufen: Microsoft-Refresh-Token rechtzeitig vor Ablauf (24 h) still erneuern */
  async function maintain() {
    const ms = (await getAccounts()).microsoft;
    if (!ms || !ms.rtBornAt || Date.now() - ms.rtBornAt < MS_RT_RENEW_MS) return;
    try {
      await microsoftAuthorize({ interactive: false, loginHint: ms.email });
    } catch (e) {
      if (e.kind === 'grant') await reportAuthProblem('microsoft'); // otherwise: next alarm in 2 h
    }
  }

  async function status() {
    const accounts = await getAccounts();
    const out = { redirectUrl: redirectUrl() };
    for (const p of ['google', 'microsoft']) {
      out[p] = { configured: !!(await clientId(p)), email: accounts[p] ? accounts[p].email || '' : null };
    }
    return out;
  }

  /** Zugriffstoken verwerfen, beim nächsten getToken wird still erneuert */
  async function invalidate(provider) {
    await setSessionToken(provider, null);
  }

  /**
   * The mail API answered 401. The first time, the token is dropped and the next getToken refreshes it.
   * A 401 again right after that forced refresh means the grant no longer works: notify and return true.
   */
  async function unauthorized(provider) {
    let again = false;
    await updateAuthState((st) => {
      again = !!st.forced[provider];
      if (again) delete st.forced[provider];
      else st.forced[provider] = true;
      return true;
    });
    await setSessionToken(provider, null);
    if (again) await reportAuthProblem(provider);
    return again;
  }

  /** The mail API answered fine: forget a pending forced refresh and this provider's sign-in problem */
  async function healthy(provider) {
    const st = await loadAuthState();
    if (!st.problems[provider] && !st.forced[provider]) return;
    await clearAuthProblem(provider);
  }

  root.CAAuth = {
    signIn,
    signOut,
    getToken,
    invalidate,
    unauthorized,
    healthy,
    maintain,
    status,
    getAccounts,
    setAccount,
    AuthNeeded,
    redirectUrl,
  };
})(self);
