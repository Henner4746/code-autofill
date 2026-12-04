package click.henrik.codeautofill

import java.net.URI

/**
 * Validates the data of a pairing link (codeautofill://pair?url=...&token=...).
 *
 * The phone only pairs with a companion that runs on the user's own PC: loopback, a private
 * LAN range, the Tailscale CGNAT range or a Tailscale / mDNS name. Anything else (public hosts,
 * public IPs, userinfo tricks, non-http schemes, short tokens) is rejected, so a link from a web
 * page or another app cannot redirect forwarded SMS codes to a server on the internet.
 *
 * Pure Kotlin on purpose (java.net.URI, no android.net.Uri), so it runs in plain JVM unit tests.
 */
object Pairing {
    const val MIN_TOKEN_LENGTH = 16

    enum class Reason { BAD_URL, HOST_NOT_ALLOWED, BAD_TOKEN }

    sealed interface Check {
        /** [display] is host[:port], shown in the confirmation dialog. */
        data class Ok(val url: String, val token: String, val display: String) : Check

        /** [display] is the host if it could be parsed, for the explanatory dialog. */
        data class Rejected(val reason: Reason, val display: String?) : Check
    }

    fun check(url: String, token: String): Check {
        val u = parse(url) ?: return Check.Rejected(Reason.BAD_URL, null)
        val host = normalizedHost(u) ?: return Check.Rejected(Reason.BAD_URL, null)
        val display = if (u.port >= 0) "$host:${u.port}" else host
        if (!hostAllowed(host)) return Check.Rejected(Reason.HOST_NOT_ALLOWED, display)
        if (!tokenOk(token)) return Check.Rejected(Reason.BAD_TOKEN, display)
        return Check.Ok(url.trim().trimEnd('/'), token.trim(), display)
    }

    /** True only for http(s) URLs without userinfo whose host is local, private or Tailscale. */
    fun isAllowedHost(url: String): Boolean {
        val u = parse(url) ?: return false
        val host = normalizedHost(u) ?: return false
        return hostAllowed(host)
    }

    fun tokenOk(token: String): Boolean {
        val t = token.trim()
        return t.length >= MIN_TOKEN_LENGTH && t.none { it.isWhitespace() || it.isISOControl() }
    }

    private fun parse(url: String): URI? {
        val s = url.trim()
        if (s.isEmpty() || s.any { it.isWhitespace() || it.isISOControl() || it == '\\' }) return null
        val u = try {
            URI(s)
        } catch (_: Exception) {
            return null
        }
        val scheme = u.scheme?.lowercase() ?: return null
        if (scheme != "http" && scheme != "https") return null
        if (u.isOpaque) return null
        // "http://192.168.1.2@evil.com" really points to evil.com: never accept userinfo at all.
        if (u.rawUserInfo != null || u.rawAuthority?.contains('@') == true) return null
        if (u.rawQuery != null || u.rawFragment != null) return null
        if (u.port > 65535) return null
        return u
    }

    /** Lowercase host without one trailing dot, or null if URI could not determine a server host. */
    private fun normalizedHost(u: URI): String? {
        val h = u.host?.lowercase()?.removeSuffix(".") ?: return null
        if (h.isEmpty()) return null
        return h
    }

    private fun hostAllowed(host: String): Boolean {
        if (host == "localhost") return true
        ipv4(host)?.let { return privateIpv4(it) }
        if (host.startsWith("[")) return false // IPv6 literals are not part of the allowlist
        if (!host.all { it.isLetterOrDigit() || it == '-' || it == '.' }) return false
        if (host.split('.').any { it.isEmpty() }) return false
        return hasSubdomainOf(host, "ts.net") || hasSubdomainOf(host, "local")
    }

    private fun hasSubdomainOf(host: String, suffix: String): Boolean =
        host.endsWith(".$suffix") && host.length > suffix.length + 1

    /** Strict dotted-quad parser: four decimal octets, no leading zeros (no octal/hex tricks). */
    internal fun ipv4(host: String): IntArray? {
        val parts = host.split('.')
        if (parts.size != 4) return null
        val out = IntArray(4)
        for ((i, p) in parts.withIndex()) {
            if (p.isEmpty() || p.length > 3 || !p.all { it in '0'..'9' }) return null
            if (p.length > 1 && p[0] == '0') return null
            val v = p.toInt()
            if (v > 255) return null
            out[i] = v
        }
        return out
    }

    private fun privateIpv4(ip: IntArray): Boolean {
        val (a, b) = ip[0] to ip[1]
        return a == 127 || // 127.0.0.0/8 loopback
            a == 10 || // 10.0.0.0/8
            (a == 172 && b in 16..31) || // 172.16.0.0/12
            (a == 192 && b == 168) || // 192.168.0.0/16
            (a == 100 && b in 64..127) // 100.64.0.0/10 (Tailscale CGNAT)
    }
}
