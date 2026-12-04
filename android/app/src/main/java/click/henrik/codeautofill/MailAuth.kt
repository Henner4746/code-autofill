package click.henrik.codeautofill

import org.json.JSONArray

/**
 * Kotlin port of companion/src/mailauth.js: is the sender domain of a mail genuine (DMARC/DKIM)?
 * Same rules and the same shared test cases (companion/test/fixtures/mailauth-cases.json, see MailAuthTest).
 */
object MailAuth {
    data class AuthResult(val method: String, val result: String, val props: Map<String, String>)

    private val TOKEN = Regex("([a-z0-9_.-]+(?:/[0-9]+)?)\\s*=\\s*(\"(?:[^\"\\\\]|\\\\.)*\"|[^\\s\";]+)", RegexOption.IGNORE_CASE)
    private val UNESCAPE = Regex("\\\\(.)")
    private val VERSION = Regex("/[0-9]+$")

    /**
     * Splits one Authentication-Results header (RFC 8601) into its results.
     * Comments in parentheses are dropped and every result is read token by token, so text a sender controls
     * (the local part in smtp.mailfrom, the domain named in an SPF comment) can never pose as "dmarc=pass".
     */
    fun parseAuthResults(header: String?): List<AuthResult> {
        val s = header.orEmpty()

        // 1) Drop comments, keep quoted strings intact
        val text = StringBuilder()
        var depth = 0
        var quoted = false
        var i = 0
        while (i < s.length) {
            val ch = s[i]
            if (quoted) {
                text.append(ch)
                if (ch == '\\' && i + 1 < s.length) text.append(s[++i])
                else if (ch == '"') quoted = false
            } else if (depth > 0) {
                when (ch) {
                    '\\' -> i++
                    '(' -> depth++
                    ')' -> depth--
                }
            } else if (ch == '(') {
                depth = 1
                text.append(' ')
            } else {
                if (ch == '"') quoted = true
                text.append(ch)
            }
            i++
        }

        // 2) Split into "method=result prop=value ..." blocks at semicolons outside quotes
        val blocks = mutableListOf<String>()
        val cur = StringBuilder()
        quoted = false
        for (j in text.indices) {
            val ch = text[j]
            if (ch == '"' && (j == 0 || text[j - 1] != '\\')) quoted = !quoted
            if (ch == ';' && !quoted) {
                blocks += cur.toString()
                cur.setLength(0)
            } else {
                cur.append(ch)
            }
        }
        blocks += cur.toString()

        // 3) Each block: the first token is method=result (the authserv-id block has none), the rest are properties
        val out = mutableListOf<AuthResult>()
        for (block in blocks) {
            val tokens = TOKEN.findAll(block.trim()).toList()
            if (tokens.isEmpty() || tokens[0].range.first != 0) continue // authserv-id or junk
            val method = tokens[0].groupValues[1].lowercase().replace(VERSION, "")
            val props = LinkedHashMap<String, String>()
            for (t in tokens.drop(1)) {
                val key = t.groupValues[1].lowercase()
                if (key !in props) props[key] = unquote(t.groupValues[2])
            }
            out += AuthResult(method, unquote(tokens[0].groupValues[2]), props)
        }
        return out
    }

    private fun unquote(v: String): String =
        (if (v.startsWith("\"")) v.substring(1, maxOf(1, v.length - 1)).replace(UNESCAPE, "$1") else v).lowercase()

    /** Domain part of header.d / header.i / header.from ("@mail.example.com", "user@example.com", "example.com"). */
    private fun domainOf(value: String?): String? = if (value.isNullOrEmpty()) null else Domains.registrable(value.substringAfterLast('@'))

    /**
     * Is the sender domain of a mail genuine (protection against forged "From:" lines)?
     * Only the TOPMOST Authentication-Results header counts: the user's own mail provider (Gmail/Outlook) wrote it.
     * Lower headers can be written by the sender.
     * @param authResults all Authentication-Results headers, topmost first
     * @param fromDomain registrable domain of the From address
     */
    fun senderVerified(authResults: List<String>?, fromDomain: String?): Boolean {
        if (fromDomain.isNullOrEmpty() || authResults.isNullOrEmpty()) return false
        val results = parseAuthResults(authResults[0])
        fun aligned(r: AuthResult, key: String) = domainOf(r.props[key]) == fromDomain

        // dmarc=pass header.from=example.com
        if (results.any { it.method == "dmarc" && it.result == "pass" && aligned(it, "header.from") }) return true
        // dkim=pass header.d=example.com or header.i=@mail.example.com (relaxed alignment: same registrable domain)
        if (results.any { it.method == "dkim" && it.result == "pass" && (aligned(it, "header.d") || aligned(it, "header.i")) }) return true
        // For its own systems Microsoft sometimes writes only "dmarc=bestguesspass" plus "compauth=pass"
        val compauth = results.any { it.method == "compauth" && it.result == "pass" }
        val bestGuess = results.any { it.method == "dmarc" && it.result == "bestguesspass" && aligned(it, "header.from") }
        return compauth && bestGuess
    }

    /**
     * All Authentication-Results header values, in message order (topmost first), from a list of
     * {"name": ..., "value": ...} objects: Gmail's payload.headers (format=full) and Graph's internetMessageHeaders
     * have the same shape.
     */
    fun authResultsFrom(headers: JSONArray?): List<String> {
        if (headers == null) return emptyList()
        val out = mutableListOf<String>()
        for (i in 0 until headers.length()) {
            val h = headers.optJSONObject(i) ?: continue
            if (h.optString("name").trim().equals("Authentication-Results", ignoreCase = true)) out += h.optString("value")
        }
        return out
    }
}
