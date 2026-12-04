package click.henrik.codeautofill

import click.henrik.codeautofill.Shared.str
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Invariant: spam, unverified, finance and TAN codes are never auto-copied, never heads-up and never inline
 * suggestions. Covers trust x finance x source (SMS, Gmail, Outlook, paired PC).
 */
class PolicyTest {
    private val services = Shared.services
    private val sources = listOf("sms", "gmail", "outlook")

    private fun code(source: String, trust: Trust, finance: Boolean) =
        Code("id-$source-$trust-$finance", "482913", source, null, "x", 0L, 600_000L, trust, finance)

    @Test
    fun matrixTrustFinanceSource() {
        for (source in sources) for (trust in Trust.entries) for (finance in listOf(false, true)) {
            val c = code(source, trust, finance)
            val direct = trust == Trust.TRUSTED && !finance
            val what = "$source/$trust/finance=$finance"
            assertEquals("autoCopy $what", direct, Policy.autoCopy(c))
            assertEquals("headsUp $what", direct, Policy.headsUp(c))
            assertEquals("inlineAutofill $what", direct, Policy.inlineAutofill(c))
            val expectedCaution = when {
                trust == Trust.SPAM -> Caution.SPAM
                trust == Trust.UNVERIFIED -> Caution.UNVERIFIED
                finance -> Caution.FINANCE
                else -> null
            }
            assertEquals("caution $what", expectedCaution, Policy.caution(c))
        }
    }

    // ------------------------------------------------------------------ SMS

    @Test
    fun smsOrdinaryCodeIsOfferedDirectly() {
        val v = Policy.classifySms(services, "Microsoft", "Ihr Microsoft-Sicherheitscode lautet 8312", null)
        assertEquals(Trust.TRUSTED, v.trust)
        assertFalse(v.finance)
        assertEquals("microsoft", v.service?.id)
        assertTrue(Policy.offeredDirectly(v.trust, v.finance))
    }

    @Test
    fun smsFixtureTanCasesAreNeverOfferedDirectly() {
        val tan = Shared.cases("extract-cases.json").filter { "tan" in Shared.strings(it.getJSONArray("tags")) }
        assertTrue(tan.isNotEmpty())
        for (c in tan) {
            // Even from a trusted, non-finance sender the payment wording alone must block the fast path
            val v = Policy.classifySms(services, "Microsoft", c.getString("text"), null)
            assertTrue("${c.getString("id")} not seen as TAN", v.finance)
            assertFalse(Policy.offeredDirectly(v.trust, v.finance))
        }
    }

    @Test
    fun smsFixtureFinanceSendersAreNeverOfferedDirectly() {
        val finance = Shared.cases("extract-cases.json").filter { "finance" in Shared.strings(it.getJSONArray("tags")) }
        assertTrue(finance.isNotEmpty())
        for (c in finance) {
            val from = c.str("from")!!
            assertTrue("sender $from is not a finance service", services.bySmsSender(from)?.finance == true)
            val v = Policy.classifySms(services, from, c.getString("text"), null)
            assertTrue(c.getString("id"), v.finance)
            assertFalse(Policy.offeredDirectly(v.trust, v.finance))
        }
    }

    @Test
    fun paymentWordingWithUmlautsAndWordBoundaries() {
        assertTrue(Policy.paymentContext("Überweisung freigeben mit Code 482913"))
        assertTrue(Policy.paymentContext("Ihre mTAN lautet 718293"))
        assertTrue(Policy.paymentContext("pushTAN: 123456"))
        assertFalse(Policy.paymentContext("Your Instagram code is 123456")) // "instagram" contains "tan" inside a word
        assertFalse(Policy.paymentContext("Bestandskunde 123456")) // "tan" inside a word
        assertFalse(Policy.paymentContext(null))
    }

    // ------------------------------------------------------------------ Mail

    private val githubPass = listOf("mx.google.com; dkim=pass header.d=github.com header.s=pf2023; dmarc=pass (p=REJECT) header.from=github.com")
    private val paypalPass = listOf("mx.google.com; dkim=pass header.i=@paypal.de header.s=pp; dmarc=pass (p=REJECT) header.from=paypal.de")
    private val githubFail = listOf("mx.google.com; dmarc=fail (p=REJECT) header.from=github.com")

    @Test
    fun mailVerifiedSenderIsTrusted() {
        for (source in listOf("gmail", "outlook")) {
            val v = Policy.classifyMail(services, source, "noreply@github.com", "Your GitHub code\nCode: 482913", githubPass, false, null)
            assertEquals(source, Trust.TRUSTED, v.trust)
            assertFalse(source, v.finance)
            assertEquals("github", v.service?.id)
        }
    }

    @Test
    fun mailSpamFolderIsSpamEvenIfVerified() {
        for (source in listOf("gmail", "outlook")) {
            val v = Policy.classifyMail(services, source, "noreply@github.com", "Code: 482913", githubPass, true, null)
            assertEquals(Trust.SPAM, v.trust)
        }
    }

    @Test
    fun mailFailedOrMissingCheckIsUnverified() {
        for (source in listOf("gmail", "outlook")) {
            assertEquals(Trust.UNVERIFIED, Policy.classifyMail(services, source, "noreply@github.com", "Code: 482913", githubFail, false, null).trust)
            assertEquals(Trust.UNVERIFIED, Policy.classifyMail(services, source, "noreply@github.com", "Code: 482913", emptyList(), false, null).trust)
            // Freemail sender: no site to match, so never trusted
            val friend = listOf("mx.google.com; dmarc=pass header.from=gmail.com")
            assertEquals(Trust.UNVERIFIED, Policy.classifyMail(services, source, "friend@gmail.com", "Code: 482913", friend, false, null).trust)
        }
    }

    @Test
    fun mailFinanceSenderAndTanWording() {
        val bank = Policy.classifyMail(services, "gmail", "service@paypal.de", "Ihr PayPal-Sicherheitscode: 482193", paypalPass, false, null)
        assertEquals(Trust.TRUSTED, bank.trust)
        assertTrue(bank.finance)
        val tan = Policy.classifyMail(services, "gmail", "noreply@github.com", "Ihre TAN für die Überweisung: 718293", githubPass, false, null)
        assertEquals(Trust.TRUSTED, tan.trust)
        assertTrue(tan.finance)
    }

    @Test
    fun outlookInternalMicrosoftMailWithoutHeaders() {
        val from = "account-security-noreply@accountprotection.microsoft.com"
        assertEquals(Trust.TRUSTED, Policy.classifyMail(services, "outlook", from, "Security code: 4819263", emptyList(), false, null).trust)
        // Only Outlook delivers Microsoft's own mail internally; via Gmail the header is always there
        assertEquals(Trust.UNVERIFIED, Policy.classifyMail(services, "gmail", from, "Security code: 4819263", emptyList(), false, null).trust)
        // Not Microsoft: no exception
        assertEquals(Trust.UNVERIFIED, Policy.classifyMail(services, "outlook", "noreply@github.com", "Code: 482913", emptyList(), false, null).trust)
    }

    @Test
    fun mailForgedHeaderBelowProviderDoesNotCount() {
        val auth = listOf(
            "mx.google.com; dmarc=fail (p=REJECT) header.from=paypal.com",
            "mx.google.com; dkim=pass header.i=@paypal.com; dmarc=pass header.from=paypal.com",
        )
        val v = Policy.classifyMail(services, "gmail", "service@paypal.com", "Code: 482913", auth, false, null)
        assertEquals(Trust.UNVERIFIED, v.trust)
    }

    // ------------------------------------------------------------------ Paired PC (companion)

    @Test
    fun companionDecisionIsKept() {
        fun c(autoSubmit: Boolean, serviceId: String? = null, finance: Boolean = false, spam: Boolean = false, verified: Boolean? = null) =
            Policy.classifyCompanion(services, autoSubmit, spam, verified, serviceId, finance)

        c(true, "github").let { assertEquals(Trust.TRUSTED, it.trust); assertFalse(it.finance) }
        // Withheld because of the bank: trusted, finance (known locally, and flagged by the companion)
        c(false, "paypal").let { assertEquals(Trust.TRUSTED, it.trust); assertTrue(it.finance) }
        c(false, "paypal", finance = true).let { assertEquals(Trust.TRUSTED, it.trust); assertTrue(it.finance) }
        // Withheld because of TAN wording: only the companion saw the text, its finance flag says so
        c(false, "github", finance = true).let { assertEquals(Trust.TRUSTED, it.trust); assertTrue(it.finance) }
        c(false, finance = true).let { assertEquals(Trust.TRUSTED, it.trust); assertTrue(it.finance) }
        // Withheld with no explanation: the sender was not trusted
        c(false, "github").let { assertEquals(Trust.UNVERIFIED, it.trust) }
        c(false).let { assertEquals(Trust.UNVERIFIED, it.trust) }
        // Explicit flags win
        c(true, "github", spam = true).let { assertEquals(Trust.SPAM, it.trust) }
        c(true, "github", verified = false).let { assertEquals(Trust.UNVERIFIED, it.trust) }
        c(false, "github", verified = true).let { assertEquals(Trust.TRUSTED, it.trust); assertTrue(it.finance) }
        c(false, "github", finance = true, spam = true).let { assertEquals(Trust.SPAM, it.trust); assertTrue(it.finance) }
        // The companion allowed it, but the app knows the service as a bank: still never offered directly
        c(true, "paypal").let { assertTrue(it.finance) }
        // A finance flag always blocks the fast path, even next to autoSubmit
        c(true, "github", finance = true).let { assertFalse(Policy.offeredDirectly(it.trust, it.finance)) }
    }

    @Test
    fun companionJsonToCode() {
        val o = JSONObject()
            .put("id", "abc").put("code", "482193").put("source", "gmail").put("from", "PayPal <service@paypal.de>")
            .put("serviceId", "paypal").put("serviceName", "PayPal").put("autoSubmit", false).put("finance", true)
            .put("receivedAt", 1000L).put("expiresAt", 601_000L)
        val c = Code.fromJson(o, services)
        assertEquals(Trust.TRUSTED, c.trust)
        assertTrue(c.finance)
        assertFalse(Policy.autoCopy(c))
        assertEquals(Caution.FINANCE, Policy.caution(c))
        // The companion's id is kept for POST /api/codes/:id/used and for its "used" events
        assertEquals("abc", c.pcId)
        assertFalse(c.used)
        assertFalse(c.test)

        val plain = Code.fromJson(JSONObject().put("id", "x").put("code", "8312").put("serviceId", JSONObject.NULL).put("autoSubmit", true), services)
        assertEquals(Trust.TRUSTED, plain.trust)
        assertFalse(plain.finance)
        assertTrue(Policy.autoCopy(plain))
        assertNull(Policy.caution(plain))
    }

    @Test
    fun companionFinanceFlagReplacesPreview() {
        // TAN wording for an otherwise ordinary service: the companion flags it, the app no longer sees the text
        val tan = JSONObject()
            .put("id", "t").put("code", "718293").put("serviceId", "github").put("autoSubmit", false).put("finance", true)
        Code.fromJson(tan, services).let {
            assertTrue(it.finance)
            assertFalse(Policy.autoCopy(it))
            assertFalse(Policy.inlineAutofill(it))
            assertEquals(Caution.FINANCE, Policy.caution(it))
        }
        // A leftover "preview" field from an old companion is ignored: no finance flag, no finance code
        val old = JSONObject()
            .put("id", "o").put("code", "482913").put("serviceId", "github").put("autoSubmit", true)
            .put("preview", "Ihre TAN für die Überweisung")
        Code.fromJson(old, services).let { assertFalse(it.finance); assertTrue(Policy.autoCopy(it)) }
        // Missing "finance" (companion up to 1.1) counts as false
        val legacy = JSONObject().put("id", "l").put("code", "482913").put("serviceId", "github").put("autoSubmit", true)
        assertFalse(Code.fromJson(legacy, services).finance)
    }

    @Test
    fun companionUsedFlagIsRead() {
        val o = JSONObject().put("id", "u").put("code", "482913").put("autoSubmit", true).put("used", true)
        assertTrue(Code.fromJson(o, services).used)
    }
}
