package click.henrik.codeautofill

import java.util.Calendar
import kotlin.math.abs
import kotlin.math.min
import kotlin.math.round

/**
 * Findet Einmal-Codes in SMS- oder Mail-Text. Kotlin-Fassung von companion/src/extract.js –
 * gleiche Regeln, gleiche Testfälle (siehe ExtractTest).
 *
 * 1. WebOTP-Format in der letzten Zeile: "@example.com #123456"
 * 2. Kandidaten in der Nähe von Wörtern wie "Code", "Bestätigungscode", "verification" …
 * 3. Fallback: genau ein eindeutiger Zahlenblock in einer kurzen Nachricht
 */
object Extract {
    data class Result(val code: String, val confidence: Double, val kind: String, val originDomain: String? = null)

    private val KEYWORDS = listOf(
        "code", "bestätigungscode", "bestaetigungscode", "sicherheitscode", "verifizierungscode", "verifikationscode",
        "einmalcode", "einmalkennwort", "einmalpasswort", "anmeldecode", "zugangscode", "freigabecode", "aktivierungscode",
        "prüfcode", "pruefcode", "kennwort", "tan", "mtan", "smstan", "pin", "otp", "passcode", "bestätigungsnummer",
        "verification", "verify", "security code", "login code", "sign-in code", "sign in code", "one-time", "one time",
        "authentication", "auth code", "confirmation code", "access code", "password", "2fa", "two-factor",
        "código", "codigo", "kod", "kód", "codice", "cod", "koodi", "kode", "κωδικός", "код", "pincode", "verificatiecode",
    )

    private val KEYWORD_RE = Regex(
        KEYWORDS.joinToString("|", "(", ")") { Regex.escape(it).replace(" ", "\\E\\s+\\Q") },
        setOf(RegexOption.IGNORE_CASE),
    )

    private val NEGATIVE_CONTEXT = Regex(
        "(bestell|order|rechnung|invoice|kunden|customer|tracking|sendung|konto|account\\s*(no|nr|number)|iban|betrag|amount|summe|total|tel\\.?|phone|telefon|hotline|plz|postleitzahl|ticket|referenz|reference|ref\\.?|artikel|item)",
        RegexOption.IGNORE_CASE,
    )

    private val WEBOTP_RE = Regex(
        "^@([a-z0-9.-]+\\.[a-z]{2,})\\s+#([A-Za-z0-9-]{3,12})(?:\\s+@([a-z0-9.-]+\\.[a-z]{2,}))?\\s*$",
        RegexOption.IGNORE_CASE,
    )

    private class Pattern(val re: Regex, val kind: String)

    private val CANDIDATES = listOf(
        Pattern(Regex("\\b[A-Z]{1,3}-(\\d{4,8})\\b"), "prefixed"),
        Pattern(Regex("(?<!\\d[.,:/-]|[\\d+])(\\d{3,4})[ \\u00a0-](\\d{3,4})(?!\\d|[.,:/-]\\d|\\s?(?:€|eur|usd|\\$|%))", RegexOption.IGNORE_CASE), "split"),
        Pattern(Regex("(?<!\\d[.,:/-]|[\\d+#€$])(\\d{4,8})(?!\\d|[.,:/-]\\d|\\s?(?:€|eur|usd|\\$|%|uhr\\b|h\\b|min\\b))", RegexOption.IGNORE_CASE), "digits"),
        Pattern(Regex("\\b(?=[A-Z0-9]*\\d)(?=[A-Z0-9]*[A-Z])([A-Z0-9]{5,10})\\b"), "alnum"),
    )
    private val PHONE_PREFIX = Regex("[+]\\s?\\d*\\s*$")
    private val PHONE_GROUPS = Regex("[+]\\d[\\d\\s()./-]*$")

    private val PRIO = mapOf("prefixed" to 4, "split" to 3, "digits" to 2, "alnum" to 1)

    // Compiled once: find() runs for every SMS and mail, score() for every candidate in it
    private val LINE_BREAK = Regex("\\r\\n?")
    private val ZERO_WIDTH = Regex("[\\u200b-\\u200d\\ufeff]")
    private val BLANKS = Regex("[ \\t]+")
    private val YEAR = Regex("^(19|20)\\d{2}$")
    private val DATE_CONTEXT = Regex(
        "[©]|copyright|\\d{1,2}\\.\\s?\\d{1,2}\\.|\\b(jan|feb|mär|mar|apr|mai|may|jun|jul|aug|sep|okt|oct|nov|dez|dec)",
        RegexOption.IGNORE_CASE,
    )
    private val SAME_DIGIT = Regex("^(\\d)\\1+$")

    private class Cand(val code: String, val kind: String, val index: Int, val end: Int, val raw: String) {
        var score = 0.0
    }

    fun normalize(text: String?): String = (text ?: "")
        .replace(LINE_BREAK, "\n")
        .replace(ZERO_WIDTH, "")
        .replace(BLANKS, " ")
        .trim()

    private fun looksLikeYear(code: String, text: String, index: Int): Boolean {
        if (!YEAR.matches(code)) return false
        val around = text.substring(maxOf(0, index - 12), min(text.length, index + code.length + 12))
        if (DATE_CONTEXT.containsMatchIn(around)) return true
        return abs(code.toInt() - Calendar.getInstance().get(Calendar.YEAR)) <= 1
    }

    private fun collect(text: String): List<Cand> {
        val all = mutableListOf<Cand>()
        for (p in CANDIDATES) {
            for (m in p.re.findAll(text)) {
                val code = if (p.kind == "split") m.groupValues[1] + m.groupValues[2] else m.groupValues[1]
                if (p.kind == "split" && code.length > 8) continue
                all += Cand(code, p.kind, m.range.first, m.range.last + 1, m.value)
            }
        }
        all.sortWith(compareBy<Cand> { it.index }.thenByDescending { PRIO[it.kind] })
        val result = mutableListOf<Cand>()
        for (c in all) {
            val overlap = result.firstOrNull { c.index < it.end && it.index < c.end }
            if (overlap != null) {
                if (PRIO[c.kind]!! > PRIO[overlap.kind]!!) result[result.indexOf(overlap)] = c
                continue
            }
            result += c
        }
        return result
    }

    private fun score(c: Cand, text: String, keywords: List<IntRange>): Double {
        var s = 0.0
        val len = c.code.length
        s += when (len) { 6 -> 3.0; 4, 5, 7, 8 -> 1.5; else -> 0.5 }
        if (c.kind == "prefixed") s += 3
        if (c.kind == "alnum") s -= 1.5
        if (c.kind == "digits" && looksLikeYear(c.code, text, c.index)) s -= 3
        if (SAME_DIGIT.matches(c.code)) s -= 2

        val lineStart = text.lastIndexOf('\n', c.index - 1) + 1
        var lineEnd = text.indexOf('\n', c.end)
        if (lineEnd == -1) lineEnd = text.length
        val line = text.substring(lineStart, lineEnd).trim()
        if (line == c.raw.trim() || line == c.code) s += 3

        var best = Double.MAX_VALUE
        for (k in keywords) {
            val kEnd = k.last + 1
            val d = when {
                kEnd <= c.index -> (c.index - kEnd).toDouble()
                c.end <= k.first -> (k.first - c.end) * 1.5
                else -> 0.0
            }
            if (d < best) best = d
        }
        s += when {
            best <= 5 -> 6.0
            best <= 25 -> 4.5
            best <= 80 -> 3.0
            best <= 200 -> 1.0
            keywords.isNotEmpty() -> -1.0
            else -> 0.0
        }
        val before = text.substring(maxOf(0, c.index - 30), c.index)
        if (NEGATIVE_CONTEXT.containsMatchIn(before)) s -= 5
        // Phone number like "+49 …"; international numbers with several groups ("+49 30 1234567",
        // "+1 (415) 555-0132") count as phone numbers too
        if (PHONE_PREFIX.containsMatchIn(before) || PHONE_GROUPS.containsMatchIn(before)) s -= 5
        return s
    }

    fun find(input: String?): Result? {
        val t = normalize(input)
        if (t.isEmpty()) return null

        val last = t.split('\n').map { it.trim() }.lastOrNull { it.isNotEmpty() } ?: ""
        WEBOTP_RE.find(last)?.let { return Result(it.groupValues[2], 1.0, "webotp", it.groupValues[1].lowercase()) }

        val keywords = KEYWORD_RE.findAll(t).map { it.range }.toList()
        val cands = collect(t)
        if (cands.isEmpty()) return null
        cands.forEach { it.score = score(it, t, keywords) }
        val sorted = cands.sortedByDescending { it.score }
        val top = sorted[0]
        val second = sorted.getOrNull(1)

        if (keywords.isEmpty()) {
            val numeric = sorted.filter { it.kind != "alnum" }
            return if (t.length <= 220 && numeric.size == 1 && numeric[0].score >= 3) {
                Result(numeric[0].code, 0.5, numeric[0].kind)
            } else null
        }
        if (top.score < 5) return null
        if (top.kind == "alnum" && top.score < 6) return null

        var conf = min(1.0, top.score / 12)
        if (second != null && second.score >= top.score - 1 && second.code != top.code) conf *= 0.6
        return Result(top.code, round(conf * 100) / 100, top.kind)
    }
}
