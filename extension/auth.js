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

  class AuthNeeded extends Error {
    constructor(provider, reason) {
      super(`Anmeldung bei ${provider === 'google' ? 'Google' : 'Microsoft'} nötig${reason ? ': ' + reason : ''}`);
      this.provider = provider;
      this.authNeeded = true;
    }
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
      throw new Error(e && e.message ? e.message : String(e));
    }
  }

  // ---------------------------------------------------------------- Google

  async function googleAuthorize({ interactive, loginHint, consent }) {
    const id = await clientId('google');
    if (!id) throw new Error('Google-Anmeldung ist in dieser Ausgabe noch nicht eingerichtet');
    const state = randomString(16);
    const p = new URLSearchParams({
      client_id: id,
      response_type: 'token',
      redirect_uri: redirectUrl(),
      scope: GOOGLE_SCOPE,
      state,
      nonce: randomString(16),
      include_granted_scopes: 'true',
    });
    if (consent) p.set('prompt', 'consent select_account');
    else if (!interactive) p.set('prompt', 'none');
    if (loginHint) p.set('login_hint', loginHint);
    const result = await webAuthFlow(`${GOOGLE_AUTH}?${p}`, interactive);
    const frag = new URLSearchParams(String(result).split('#')[1] || '');
    if (frag.get('error')) throw new Error(`Google: ${frag.get('error')}`);
    if (frag.get('state') !== state) throw new Error('Google: Antwort passt nicht zur Anfrage (state)');
    const token = frag.get('access_token');
    if (!token) throw new Error('Google: kein Zugriffstoken erhalten');
    await setSessionToken('google', token, frag.get('expires_in'));
    return token;
  }

  // ---------------------------------------------------------------- Microsoft

  async function msTokenRequest(params) {
    const id = await clientId('microsoft');
    const res = await fetch(`${MS_BASE}/token`, {
      method: 'POST',
      headers: { 'content-type': 'application/x-www-form-urlencoded' },
      body: new URLSearchParams({ client_id: id, scope: MS_SCOPE, ...params }),
    });
    const j = await res.json().catch(() => ({}));
    if (!res.ok || !j.access_token) throw new Error(`Microsoft: ${j.error_description || j.error || res.status}`);
    return j;
  }

  async function microsoftAuthorize({ interactive, loginHint }) {
    const id = await clientId('microsoft');
    if (!id) throw new Error('Microsoft-Anmeldung ist in dieser Ausgabe noch nicht eingerichtet');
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
    if (q.get('error')) throw new Error(`Microsoft: ${q.get('error_description') || q.get('error')}`);
    if (q.get('state') !== state) throw new Error('Microsoft: Antwort passt nicht zur Anfrage (state)');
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
    clearAuthProblem(provider);
    return (await getAccounts())[provider];
  }

  async function signOut(provider) {
    await setAccount(provider, null);
    await setSessionToken(provider, null);
    clearAuthProblem(provider);
  }

  /** Gültiges Zugriffstoken – erneuert still; wirft AuthNeeded, wenn der Nutzer selbst klicken muss */
  async function getToken(provider) {
    const account = (await getAccounts())[provider];
    if (!account) return null; // nicht angemeldet
    const cached = await getSessionToken(provider);
    if (cached) return cached;
    try {
      if (provider === 'google') return await googleAuthorize({ interactive: false, loginHint: account.email });
      const old = !account.rtBornAt || Date.now() - account.rtBornAt > MS_RT_RENEW_MS;
      if (account.refreshToken && !old) {
        try {
          return await microsoftRefresh(account);
        } catch {
          /* weiter mit stiller Neu-Anmeldung */
        }
      }
      return await microsoftAuthorize({ interactive: false, loginHint: account.email });
    } catch (e) {
      reportAuthProblem(provider);
      throw new AuthNeeded(provider, e.message);
    }
  }

  /** Vom Alarm aufgerufen: Microsoft-Refresh-Token rechtzeitig vor Ablauf (24 h) still erneuern */
  async function maintain() {
    const ms = (await getAccounts()).microsoft;
    if (!ms || !ms.rtBornAt || Date.now() - ms.rtBornAt < MS_RT_RENEW_MS) return;
    try {
      await microsoftAuthorize({ interactive: false, loginHint: ms.email });
    } catch {
      reportAuthProblem('microsoft');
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

  function reportAuthProblem(provider) {
    chrome.action.setBadgeText({ text: '!' });
    chrome.action.setBadgeBackgroundColor({ color: '#b00020' });
    chrome.notifications.create(`reauth-${provider}`, {
      type: 'basic',
      iconUrl: 'icon128.png',
      title: 'Code Autofill: Anmeldung erneuern',
      message: `Die Verbindung zu ${provider === 'google' ? 'Gmail' : 'Outlook'} ist abgelaufen. Zum erneuten Anmelden hier klicken.`,
      priority: 1,
    });
  }

  function clearAuthProblem(provider) {
    chrome.notifications.clear(`reauth-${provider}`);
    chrome.action.setBadgeText({ text: '' });
  }

  /** Zugriffstoken verwerfen (z. B. nach HTTP 401), beim nächsten getToken wird still erneuert */
  async function invalidate(provider) {
    await setSessionToken(provider, null);
  }

  root.CAAuth = { signIn, signOut, getToken, invalidate, maintain, status, getAccounts, setAccount, AuthNeeded, redirectUrl };
})(self);
