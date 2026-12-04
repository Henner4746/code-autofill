package click.henrik.codeautofill

/** How far the sender of a code can be trusted. */
enum class Trust {
    /** SMS, or a mail whose sender domain passed DMARC/DKIM and that was not in the spam folder. */
    TRUSTED,

    /** Mail whose sender could not be verified (no aligned DMARC/DKIM pass, or an unknown sender). */
    UNVERIFIED,

    /** Mail from the spam / junk folder. */
    SPAM,
}

/** Why a code is shown with a warning instead of being offered right away. */
enum class Caution { SPAM, UNVERIFIED, FINANCE }

/**
 * Pure decisions about what happens with a new code (unit-tested in PolicyTest).
 *
 * Invariant (same as the companion and the extension): spam, unverified, finance and TAN codes are never
 * auto-copied, never sent as heads-up notifications and never offered as inline autofill. They still appear in
 * the code list and as a silent notification, and copying them takes a tap.
 */
object Policy {
    data class Verdict(val trust: Trust, val finance: Boolean, val service: Service?)

    /**
     * TAN / payment approval wording, same as companion/src/ingest.js. Word boundaries via lookarounds instead of
     * \b, because \b does not treat umlauts ("Überweisung") as letters.
     */
    private val PAYMENT = Regex(
        "(?<![\\p{L}\\p{N}])(m?tan|pushtan|überweisung|ueberweisung|zahlungsfreigabe|transaktion|transaction|payment|zahlung|auftrag)(?![\\p{L}\\p{N}])",
        RegexOption.IGNORE_CASE,
    )

    fun paymentContext(text: String?): Boolean = PAYMENT.containsMatchIn(text.orEmpty())

    /**
     * SMS has no sender check to run, so its trust is TRUSTED; banks, payment services and TAN wording still make
     * it a finance code.
     */
    fun classifySms(services: Services, from: String?, text: String, originDomain: String?): Verdict {
        val origin = services.resolveSms(from, text, originDomain)
        return Verdict(Trust.TRUSTED, origin.service?.finance == true || paymentContext(text), origin.service)
    }

    /**
     * Mail read directly from Gmail or Outlook (same rule as companion/src/ingest.js): trusted only if the sender
     * maps to a site, the mail was not in spam, and the topmost Authentication-Results header verifies the sender
     * domain. Microsoft's own security mails to Outlook.com often carry no such header at all; those count as
     * genuine when the sender is Microsoft.
     * @param text subject + "\n" + body
     */
    fun classifyMail(
        services: Services,
        source: String,
        from: String,
        text: String,
        authResults: List<String>,
        spam: Boolean,
        originDomain: String?,
    ): Verdict {
        val origin = services.resolveMail(from, originDomain)
        val fromDomain = Domains.registrable(from.lowercase().substringAfterLast('@'))
        val internalMs = source == "outlook" && authResults.isEmpty() && origin.service?.id == "microsoft"
        val trust = when {
            spam -> Trust.SPAM
            origin.domains.isNotEmpty() && (internalMs || MailAuth.senderVerified(authResults, fromDomain)) -> Trust.TRUSTED
            else -> Trust.UNVERIFIED
        }
        return Verdict(trust, origin.service?.finance == true || paymentContext(text), origin.service)
    }

    /**
     * Code that the paired PC (companion) found. The companion already decided `autoSubmit`, which is false for
     * untrusted senders, banks/payment services and TAN wording. If the companion sends explicit `spam` or
     * `verified` flags they are used; otherwise a withheld code that the finance check cannot explain is
     * treated as coming from an unverified sender.
     * @param financeFlag the companion's `finance` field (bank/payment service or TAN/payment wording); the
     *   companion sends no message text since 1.2, so the wording check happens there
     */
    fun classifyCompanion(
        services: Services,
        autoSubmit: Boolean,
        spam: Boolean,
        verified: Boolean?,
        serviceId: String?,
        financeFlag: Boolean,
    ): Verdict {
        val service = services.byId(serviceId)
        val finance = service?.finance == true || financeFlag
        val trust = when {
            spam -> Trust.SPAM
            verified == false -> Trust.UNVERIFIED
            autoSubmit || finance || verified == true -> Trust.TRUSTED
            else -> Trust.UNVERIFIED
        }
        return Verdict(trust, finance || (trust == Trust.TRUSTED && !autoSubmit), service)
    }

    /** Only trusted, non-finance codes get the fast path. */
    fun offeredDirectly(trust: Trust, finance: Boolean): Boolean = trust == Trust.TRUSTED && !finance

    /** Put on the clipboard without a tap (if the user enabled the clipboard switch). */
    fun autoCopy(c: Code): Boolean = offeredDirectly(c.trust, c.finance)

    /** Heads-up notification on the "New codes" channel; everything else goes to the silent channel. */
    fun headsUp(c: Code): Boolean = offeredDirectly(c.trust, c.finance)

    /** Offered as an inline suggestion in the keyboard strip by the autofill service. */
    fun inlineAutofill(c: Code): Boolean = offeredDirectly(c.trust, c.finance)

    /** Warning shown with the code, or null for a trusted, ordinary code. Spam beats unverified beats finance. */
    fun caution(trust: Trust, finance: Boolean): Caution? = when {
        trust == Trust.SPAM -> Caution.SPAM
        trust == Trust.UNVERIFIED -> Caution.UNVERIFIED
        finance -> Caution.FINANCE
        else -> null
    }

    fun caution(c: Code): Caution? = caution(c.trust, c.finance)
}
