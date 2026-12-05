package click.henrik.codeautofill

/** Pure formatting helpers (no Android types, unit-tested in FormatTest). */
object Format {
    private val DIGITS_4_TO_8 = Regex("^\\d{4,8}$")

    /**
     * Groups a numeric code for reading aloud and matching by eye: 1234 -> "12 34",
     * 12345 -> "12 345", 123456 -> "123 456", 1234567 -> "123 4567", 12345678 -> "1234 5678".
     * Anything else (letters, other lengths) is returned unchanged.
     */
    fun groupCode(code: String): String {
        if (!DIGITS_4_TO_8.matches(code)) return code
        val head = code.length / 2
        return code.substring(0, head) + " " + code.substring(head)
    }

    /**
     * Name for the lock-screen (public) version of a code notification. It must never contain
     * digits, so a code or a phone number cannot leak: the service name is used only if it has
     * no digits, otherwise the source (SMS, Gmail, Outlook).
     */
    fun publicName(service: String?, source: String): String {
        val s = service?.trim().orEmpty()
        if (s.isNotEmpty() && s.none { it.isDigit() }) return s
        val src = when (source) { "sms" -> "SMS"; "gmail" -> "Gmail"; "outlook" -> "Outlook"; else -> source }
        return src.filterNot { it.isDigit() }.trim().ifEmpty { "SMS" }
    }
}

/** Notification IDs. Code notifications use their own range so they never replace another notification. */
object NotificationIds {
    const val SYNC = 1
    const val UPDATE = 3
    const val REAUTH_BASE = 2000 // + Provider.ordinal (2000 Google, 2001 Microsoft)
    const val CODE_BASE = 10_000
    const val CODE_RANGE = 0x10000

    /** Always in [CODE_BASE, CODE_BASE + CODE_RANGE), far above the reauth and sync IDs. */
    fun forCode(codeId: String): Int = CODE_BASE + (codeId.hashCode() and (CODE_RANGE - 1))
}
