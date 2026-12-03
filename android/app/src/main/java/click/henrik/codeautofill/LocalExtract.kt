package click.henrik.codeautofill

/**
 * Notlösung, wenn der PC nicht erreichbar ist: einfache Code-Erkennung direkt auf dem Handy.
 * (Die gründliche Erkennung macht der Code-Dienst auf dem PC.)
 */
object LocalExtract {
    private val keyword = Regex(
        "(code|bestätigung|sicherheits|verifi|einmal|kennwort|passcode|otp|pin|tan|verification|security|login|anmelde)",
        RegexOption.IGNORE_CASE,
    )
    private val webOtp = Regex("""^@([a-z0-9.-]+\.[a-z]{2,})\s+#([A-Za-z0-9-]{3,12})""", RegexOption.MULTILINE)
    private val prefixed = Regex("""\b[A-Z]{1,3}-(\d{4,8})\b""")
    private val digits = Regex("""(?<![\d.,:/+-])(\d{4,8})(?![\d]|[.,]\d)""")

    fun extract(text: String): String? {
        webOtp.findAll(text).lastOrNull()?.let { return it.groupValues[2] }
        prefixed.find(text)?.let { return it.groupValues[1] }
        if (!keyword.containsMatchIn(text)) return null
        val all = digits.findAll(text).map { it.groupValues[1] }.toList()
        return all.firstOrNull { it.length == 6 } ?: all.firstOrNull()
    }
}
