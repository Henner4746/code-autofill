'use strict';

// Pairing link for the Android app: codeautofill://pair?url=<companion URL>&token=<phone token>.
//
// The app only pairs with a companion on the user's own PC and rejects everything else
// (android/app/src/main/java/click/henrik/codeautofill/Pairing.kt). This module applies the same
// allowlist on the PC side, so setup never offers a link the phone would refuse:
//   - http or https, no userinfo, no query, no fragment, port 1..65535
//   - host is localhost, 127/8, 10/8, 172.16/12, 192.168/16, 100.64/10 (Tailscale),
//     or a subdomain of ts.net (Tailscale MagicDNS) or local (mDNS)
//   - no IPv6 literals, no shortened, octal or integer IPv4 forms, no public names or addresses
// Where java.net.URI on the phone is lenient in odd ways (empty port, port 0), this check is stricter:
// whatever passes here must also pass on the phone. test/fixtures/pairing-hosts.json holds the shared cases.

const MIN_TOKEN_LENGTH = 16; // Pairing.MIN_TOKEN_LENGTH

const LABEL = /^[a-z0-9]([a-z0-9-]*[a-z0-9])?$/;

// Whitespace or an ISO control character (U+0000..U+001F, U+007F..U+009F), like Kotlin's isWhitespace/isISOControl.
function hasSpaceOrControl(s) {
  for (const ch of s) {
    const c = ch.codePointAt(0);
    if (c <= 0x1f || (c >= 0x7f && c <= 0x9f) || /\s/.test(ch)) return true;
  }
  return false;
}

/** Strict dotted quad: four decimal octets, no leading zeros. Returns the octets or null. */
function ipv4(host) {
  const parts = String(host).split('.');
  if (parts.length !== 4) return null;
  const out = [];
  for (const p of parts) {
    if (!/^\d{1,3}$/.test(p) || (p.length > 1 && p[0] === '0')) return null;
    const v = Number(p);
    if (v > 255) return null;
    out.push(v);
  }
  return out;
}

function privateIpv4([a, b]) {
  return (
    a === 127 || // 127.0.0.0/8 loopback
    a === 10 || // 10.0.0.0/8
    (a === 172 && b >= 16 && b <= 31) || // 172.16.0.0/12
    (a === 192 && b === 168) || // 192.168.0.0/16
    (a === 100 && b >= 64 && b <= 127) // 100.64.0.0/10 (Tailscale CGNAT)
  );
}

function isSubdomainOf(host, suffix) {
  return host.endsWith(`.${suffix}`) && host.length > suffix.length + 1;
}

/**
 * True if the phone app accepts this host: loopback, private LAN, Tailscale or mDNS.
 * Takes a host as it appears in a URL (case and one trailing dot on names are ignored).
 */
function isPairingHost(rawHost) {
  if (typeof rawHost !== 'string' || !rawHost) return false;
  let host = rawHost.toLowerCase();
  const trailingDot = host.endsWith('.');
  if (trailingDot) host = host.slice(0, -1);
  if (!host) return false;
  if (host === 'localhost') return true;
  const ip = ipv4(host);
  // The phone's URI parser does not take "192.168.1.2." as an address, so neither do we.
  if (ip) return !trailingDot && privateIpv4(ip);
  const labels = host.split('.');
  if (!labels.every((l) => LABEL.test(l))) return false;
  return isSubdomainOf(host, 'ts.net') || isSubdomainOf(host, 'local');
}

/** Splits an http(s) URL into its parts, or returns null if the phone would not accept its shape. */
function parsePairingUrl(url) {
  if (typeof url !== 'string') return null;
  const s = url.trim();
  if (!s || hasSpaceOrControl(s) || s.includes('\\')) return null;
  const m = /^(https?):\/\/([^/?#]*)(\/[^?#]*)?$/i.exec(s); // no query, no fragment
  if (!m) return null;
  const [, scheme, authority, path = ''] = m;
  // "http://192.168.1.2@evil.com" really points to evil.com: never accept userinfo at all.
  if (authority.includes('@')) return null;
  if (path && !/^\/[A-Za-z0-9\-._~%/]*$/.test(path)) return null;
  // A bracket (IPv6 literal) or a second colon fails here on purpose.
  const hp = /^([^:[\]]+)(?::(\d{1,5}))?$/.exec(authority);
  if (!hp) return null;
  const port = hp[2] === undefined ? null : Number(hp[2]);
  if (port !== null && (port < 1 || port > 65535)) return null;
  return { scheme: scheme.toLowerCase(), host: hp[1], port, path };
}

/** True only for http(s) URLs without userinfo whose host the phone app accepts. */
function isPairingUrl(url) {
  const u = parsePairingUrl(url);
  return !!u && isPairingHost(u.host);
}

/** Same rule as the app: at least 16 characters, no whitespace or control characters. */
function tokenOk(token) {
  if (typeof token !== 'string') return false;
  const s = token.trim();
  return s.length >= MIN_TOKEN_LENGTH && !hasSpaceOrControl(s);
}

// encodeURIComponent leaves !'()* alone; the link is passed through a quoted adb shell command, so encode them too.
function encodeParam(v) {
  return encodeURIComponent(v).replace(/[!'()*]/g, (c) => `%${c.charCodeAt(0).toString(16).toUpperCase()}`);
}

/**
 * Builds the companion URL and the codeautofill:// pairing link for one address.
 * Throws if the phone app would reject the address, the port or the token.
 */
function pairingLink({ host, port, token }) {
  const url = `http://${host}:${port}`;
  if (!isPairingUrl(url)) throw new Error(`not a LAN, Tailscale or loopback address: ${url}`);
  if (!tokenOk(token)) throw new Error('phone token is too short or contains whitespace');
  return { url, link: `codeautofill://pair?url=${encodeParam(url)}&token=${encodeParam(token.trim())}` };
}

const VIRTUAL_ADAPTER = /vethernet|virtualbox|vmware|wsl|hyper-v/i;

// Home network first, then Tailscale, then other private ranges.
function rank(ip) {
  if (ip.startsWith('192.168.')) return 0;
  const [a, b] = ipv4(ip) || [];
  if (a === 100 && b >= 64 && b <= 127) return 1;
  return 2;
}

/**
 * IPv4 addresses of this PC that the phone can reach and the app accepts, best first.
 * Loopback is left out (the phone's 127.0.0.1 is the phone), and so are public, link-local and
 * virtual-adapter addresses. `interfaces` defaults to os.networkInterfaces().
 */
function candidateAddresses(interfaces = require('node:os').networkInterfaces()) {
  const out = [];
  for (const [name, list] of Object.entries(interfaces || {})) {
    if (VIRTUAL_ADAPTER.test(name)) continue;
    for (const i of list || []) {
      const v4 = i && (i.family === 'IPv4' || i.family === 4);
      if (v4 && !i.internal && isPairingHost(i.address) && !i.address.startsWith('127.')) out.push({ name, ip: i.address });
    }
  }
  return out.map((x, n) => ({ ...x, n })).sort((a, b) => rank(a.ip) - rank(b.ip) || a.n - b.n).map(({ name, ip }) => ({ name, ip }));
}

module.exports = { MIN_TOKEN_LENGTH, ipv4, isPairingHost, parsePairingUrl, isPairingUrl, tokenOk, pairingLink, candidateAddresses };
