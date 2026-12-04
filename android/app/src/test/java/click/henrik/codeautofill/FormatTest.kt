package click.henrik.codeautofill

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class FormatTest {
    @Test
    fun groupsFourToEightDigits() {
        assertEquals("12 34", Format.groupCode("1234"))
        assertEquals("12 345", Format.groupCode("12345"))
        assertEquals("123 456", Format.groupCode("123456"))
        assertEquals("123 4567", Format.groupCode("1234567"))
        assertEquals("1234 5678", Format.groupCode("12345678"))
    }

    @Test
    fun leavesOtherCodesUnchanged() {
        assertEquals("123", Format.groupCode("123"))
        assertEquals("123456789", Format.groupCode("123456789"))
        assertEquals("4FK9B", Format.groupCode("4FK9B"))
        assertEquals("", Format.groupCode(""))
    }

    @Test
    fun publicNameNeverContainsDigits() {
        assertEquals("Google", Format.publicName("Google", "gmail"))
        assertEquals("SMS", Format.publicName(null, "sms"))
        assertEquals("SMS", Format.publicName("+49 170 1234567", "sms"))
        assertEquals("Outlook", Format.publicName("1&1", "outlook"))
        assertEquals("Gmail", Format.publicName("  ", "gmail"))
        for (n in listOf(Format.publicName("Bank 24", "sms"), Format.publicName(null, "x9"))) {
            assertFalse(n, n.any { it.isDigit() })
        }
    }

    @Test
    fun codeNotificationIdsNeverCollideWithOtherIds() {
        val ids = listOf("", "a", "sms-1", "gmail-18c2f", "outlook-AAMk", "x".repeat(200)) +
            (0 until 5000).map { "id-$it" }
        for (id in ids) {
            val nid = NotificationIds.forCode(id)
            assertTrue(nid >= NotificationIds.CODE_BASE)
            assertTrue(nid < NotificationIds.CODE_BASE + NotificationIds.CODE_RANGE)
            assertTrue(nid != NotificationIds.SYNC)
            assertTrue(nid != NotificationIds.REAUTH_BASE)
            assertTrue(nid != NotificationIds.REAUTH_BASE + 1)
        }
        assertEquals(NotificationIds.forCode("same"), NotificationIds.forCode("same"))
    }
}
