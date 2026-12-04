package click.henrik.codeautofill

import click.henrik.codeautofill.PersistPolicy.MAX_AGE_MS
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class BookkeepingTest {
    private val t0 = 1_800_000_000_000L

    @Test
    fun timeStampIsWrittenAtMostEveryFewMinutesUnlessSomethingChanged() {
        assertTrue("never written", PersistPolicy.due(t0, 0, changed = false))
        assertFalse(PersistPolicy.due(t0 + 45_000, t0, changed = false))
        assertTrue(PersistPolicy.due(t0 + 45_000, t0, changed = true))
        assertFalse(PersistPolicy.due(t0 + MAX_AGE_MS - 1, t0, changed = false))
        assertTrue(PersistPolicy.due(t0 + MAX_AGE_MS, t0, changed = false))
        assertTrue("clock went backwards", PersistPolicy.due(t0 - 1, t0, changed = false))
    }

    @Test
    fun longPollsAreKeptInMemoryAndWrittenEveryFiveMinutes() {
        val book = PcLinkBook(lastSync = 0, lastError = "")
        var writes = 0
        // One long poll every 45 s for an hour, as with the companion holding /api/wait
        for (i in 0 until 80) {
            val now = t0 + i * 45_000L
            val w = book.synced(now)
            assertEquals("always current in memory", now, book.lastSync)
            if (w != null) {
                writes++
                assertEquals(now, w.lastSync)
                assertNull("no error to clear", w.lastError)
            }
        }
        // 80 polls in 60 min: the first one and then one about every 5 minutes, instead of 80 writes
        assertEquals(12, writes)
    }

    @Test
    fun errorIsWrittenOnceAndTheReturningLinkAtOnce() {
        val book = PcLinkBook(lastSync = t0, lastError = "")
        assertNull(book.synced(t0 + 45_000))

        val down = book.failed("timeout")
        assertEquals(PcLinkBook.Write(null, "timeout"), down)
        assertEquals("timeout", book.lastError)
        assertNull("same error again: nothing to write", book.failed("timeout"))
        assertEquals(PcLinkBook.Write(null, "refused"), book.failed("refused"))

        // The PC answers again 10 s later: the cleared error and the time are written together
        val back = book.synced(t0 + 55_000)
        assertEquals(PcLinkBook.Write(t0 + 55_000, ""), back)
        assertEquals("", book.lastError)
        assertNull(book.synced(t0 + 100_000))
    }

    @Test
    fun startsFromTheWrittenValues() {
        val book = PcLinkBook(lastSync = t0, lastError = "old")
        assertEquals(t0, book.lastSync)
        assertEquals("old", book.lastError)
        assertNull("the same error is already written", book.failed("old"))
        assertEquals(PcLinkBook.Write(t0 + 1_000, ""), book.synced(t0 + 1_000))
    }

    @Test
    fun pcCountsAsConnectedFor90SecondsAfterItsLastAnswer() {
        assertFalse("never answered", PcLinkBook.connected(0, t0))
        assertTrue(PcLinkBook.connected(t0, t0))
        assertTrue(PcLinkBook.connected(t0, t0 + PcLinkBook.CONNECTED_MS - 1))
        assertFalse(PcLinkBook.connected(t0, t0 + PcLinkBook.CONNECTED_MS))
        val book = PcLinkBook(lastSync = 0, lastError = "")
        book.synced(t0)
        assertTrue(book.connected(t0 + 45_000))
        assertFalse(book.connected(t0 + 90_000))
    }

    @Test
    fun smsForwardFitsInTheReceiverBudget() {
        assertEquals(SmsBudget.CONNECT_MS to SmsBudget.READ_MS, SmsBudget.forwardTimeouts(SmsBudget.TOTAL_MS))
        assertEquals(SmsBudget.CONNECT_MS to SmsBudget.READ_MS, SmsBudget.forwardTimeouts(8_000))
        assertEquals(3_000 to 3_000, SmsBudget.forwardTimeouts(6_000))
        assertEquals(1_000 to 1_000, SmsBudget.forwardTimeouts(2_000))
        assertEquals(500 to 500, SmsBudget.forwardTimeouts(SmsBudget.MIN_FORWARD_MS))
        assertNull(SmsBudget.forwardTimeouts(SmsBudget.MIN_FORWARD_MS - 1))
        assertNull(SmsBudget.forwardTimeouts(-5_000))
        // Never more than what is left
        for (left in SmsBudget.MIN_FORWARD_MS..SmsBudget.TOTAL_MS step 250) {
            val (c, r) = SmsBudget.forwardTimeouts(left)!!
            assertTrue(c > 0 && r > 0 && c + r <= left)
        }
    }
}
