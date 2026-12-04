package click.henrik.codeautofill

import click.henrik.codeautofill.Shared.str
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Runs every case of companion/test/fixtures/extract-cases.json, the same file companion/test/extract.test.js
 * uses, so both extractors must agree on every text.
 */
class ExtractTest {
    private val cases = Shared.cases("extract-cases.json")

    @Test
    fun fixtureIsComplete() {
        assertTrue("only ${cases.size} cases", cases.size >= 25)
        val tags = cases.flatMap { Shared.strings(it.getJSONArray("tags")) }.toSet()
        for (tag in listOf("de", "en", "webotp", "finance", "tan", "false-positive")) assertTrue("no \"$tag\" case", tag in tags)
        assertEquals("duplicate case id", cases.size, cases.map { it.getString("id") }.toSet().size)
    }

    @Test
    fun sameResultsAsCompanion() {
        val failures = cases.mapNotNull { c ->
            val id = c.getString("id")
            val r = Extract.find(c.getString("text"))
            val expected = c.str("expected")
            val expectedOrigin = c.str("originDomain")
            when {
                r?.code != expected -> "$id: expected $expected, got ${r?.code}"
                r != null && r.originDomain != expectedOrigin -> "$id: origin expected $expectedOrigin, got ${r.originDomain}"
                else -> null
            }
        }
        assertTrue("${failures.size} of ${cases.size} cases differ:\n" + failures.joinToString("\n"), failures.isEmpty())
    }

    @Test
    fun internationalPhoneNumberIsNotACode() {
        assertNull(Extract.find("To verify, call +49 30 1234567."))
        assertEquals("482913", Extract.find("Your security code is 482913. If this was not you, call +49 30 1234567.")?.code)
    }
}
