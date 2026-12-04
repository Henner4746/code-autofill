package click.henrik.codeautofill

import click.henrik.codeautofill.Shared.str
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Runs every case of companion/test/fixtures/mailauth-cases.json, the same file companion/test/mailauth.test.js
 * uses, plus the header parsing of the Gmail and Graph clients.
 */
class MailAuthTest {
    private val cases = Shared.cases("mailauth-cases.json")

    @Test
    fun fixtureIsComplete() {
        val ids = cases.map { it.getString("id") }
        for (id in listOf("dmarc-fail", "dmarc-none", "gmail-dmarc-pass", "dkim-pass-unaligned-third-party", "spoofed-header-added-by-sender")) {
            assertTrue("missing case $id", id in ids)
        }
        assertTrue("no case with several headers", cases.any { it.getJSONArray("authResults").length() > 1 })
        assertEquals("duplicate case id", ids.size, ids.toSet().size)
    }

    @Test
    fun sameResultsAsCompanion() {
        val failures = cases.mapNotNull { c ->
            val got = MailAuth.senderVerified(Shared.strings(c.getJSONArray("authResults")), c.str("fromDomain"))
            if (got != c.getBoolean("expected")) "${c.getString("id")}: expected ${c.getBoolean("expected")}, got $got" else null
        }
        assertTrue("${failures.size} of ${cases.size} cases differ:\n" + failures.joinToString("\n"), failures.isEmpty())
    }

    @Test
    fun parseDropsCommentsAndAuthservId() {
        val r = MailAuth.parseAuthResults(
            "mx.google.com; spf=pass (google.com: dmarc=pass header.from=x.com) smtp.mailfrom=a@b.com; dmarc=pass (p=NONE) header.from=\"Example.COM\"",
        )
        assertEquals(
            listOf(
                MailAuth.AuthResult("spf", "pass", mapOf("smtp.mailfrom" to "a@b.com")),
                MailAuth.AuthResult("dmarc", "pass", mapOf("header.from" to "example.com")),
            ),
            r,
        )
    }

    @Test
    fun parseToleratesGarbage() {
        assertEquals(emptyList<MailAuth.AuthResult>(), MailAuth.parseAuthResults(""))
        assertEquals(emptyList<MailAuth.AuthResult>(), MailAuth.parseAuthResults(null))
        assertEquals(emptyList<MailAuth.AuthResult>(), MailAuth.parseAuthResults("((( unbalanced"))
    }

    @Test
    fun registrableDomain() {
        assertEquals("google.com", Domains.registrable("accounts.google.com"))
        assertEquals("discord.com", Domains.registrable("@email.discord.com"))
        assertEquals("evil.io", Domains.registrable("paypal.com.evil.io"))
        assertEquals("example.co.uk", Domains.registrable("login.example.co.uk"))
        assertNull(Domains.registrable("co.uk"))
        assertNull(Domains.registrable("none"))
        assertNull(Domains.registrable("192.168.1.10"))
        // A DKIM signature of attacker.co.uk must not align with victim.co.uk
        assertTrue(Domains.registrable("attacker.co.uk") != Domains.registrable("victim.co.uk"))
    }

    private fun header(name: String, value: String) = JSONObject().put("name", name).put("value", value)

    @Test
    fun gmailHeadersAreRead() {
        val top = "mx.google.com; dkim=pass header.i=@github.com; dmarc=pass (p=REJECT) header.from=github.com"
        val lower = "relay.example.net; dmarc=fail header.from=github.com"
        val msg = JSONObject()
            .put("id", "m1")
            .put("internalDate", "1700000000000")
            .put("labelIds", JSONArray().put("INBOX"))
            .put(
                "payload",
                JSONObject().put("mimeType", "text/plain").put(
                    "headers",
                    JSONArray()
                        .put(header("From", "GitHub <noreply@github.com>"))
                        .put(header("Subject", "Your code"))
                        .put(header("ARC-Authentication-Results", "i=1; mx.google.com; dmarc=pass header.from=evil.example"))
                        .put(header("Authentication-Results", top))
                        .put(header("authentication-results", lower)),
                ),
            )
        val m = GmailClient.parse(msg)
        assertEquals(listOf(top, lower), m.authResults)
        assertEquals("noreply@github.com", m.from)
        assertTrue(MailAuth.senderVerified(m.authResults, Domains.registrable(m.from.substringAfterLast('@'))))
    }

    @Test
    fun graphInternetMessageHeadersAreRead() {
        val top = "spf=pass (sender IP is 40.92.0.1) smtp.mailfrom=accountprotection.microsoft.com; dkim=pass " +
            "(signature was verified) header.d=accountprotection.microsoft.com;dmarc=pass action=none " +
            "header.from=accountprotection.microsoft.com;compauth=pass reason=100"
        val msg = JSONObject()
            .put("id", "g1")
            .put("subject", "Microsoft account security code")
            .put("receivedDateTime", "2026-12-04T10:00:00Z")
            .put("from", JSONObject().put("emailAddress", JSONObject().put("name", "Microsoft").put("address", "account-security-noreply@accountprotection.microsoft.com")))
            .put("body", JSONObject().put("contentType", "text").put("content", "Security code: 482913"))
            .put("internetMessageHeaders", JSONArray().put(header("Received", "from x")).put(header("Authentication-Results", top)))
        val m = GraphClient.parse(msg, spam = false)
        assertEquals(listOf(top), m.authResults)
        assertTrue(MailAuth.senderVerified(m.authResults, "microsoft.com"))

        // Without $select the property is missing: no headers, not a crash
        val bare = GraphClient.parse(JSONObject().put("id", "g2"), spam = false)
        assertEquals(emptyList<String>(), bare.authResults)
    }

    @Test
    fun servicesFromSharedList() {
        val s = Shared.services
        assertEquals("microsoft", s.byDomain("accountprotection.microsoft.com")?.id)
        assertEquals("aws", s.byDomain("verify.signin.aws")?.id)
        assertNull(s.byDomain("paypal.com.evil.io"))
        assertTrue(s.byId("paypal")!!.finance)
        assertTrue(!s.byId("github")!!.finance)
        assertEquals(listOf("meinebank.de"), s.resolveMail("noreply@login.meinebank.de", null).domains)
        assertEquals(emptyList<String>(), s.resolveMail("someone@gmail.com", null).domains)
        assertEquals("google", s.resolveSms("+4915112345678", "G-123456 ist dein Google-Bestätigungscode", null).service?.id)
        assertEquals("example.co.uk", s.resolveSms("+4915112345678", "Code 112233", "login.example.co.uk").domains.first())
    }
}
