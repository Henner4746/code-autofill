package click.henrik.codeautofill

/**
 * Per-poll bookkeeping of the background loops is kept in memory and written to SharedPreferences only when it
 * matters: every apply() wakes the SharedPreferences writer thread, and the PC long poll ends every 45 s, the
 * mail poll every 3 s during a burst. Pure and unit-tested (BookkeepingTest).
 */
object PersistPolicy {
    /** A value that only moved forward in time is written at most this often. */
    const val MAX_AGE_MS = 5 * 60_000L

    /**
     * Whether a time stamp must be written now.
     * @param writtenAt the value last written (0 = never)
     * @param changed something a restart must not lose happened (the PC link came back, new mail was read)
     */
    fun due(now: Long, writtenAt: Long, changed: Boolean): Boolean =
        changed || writtenAt <= 0 || now < writtenAt || now - writtenAt >= MAX_AGE_MS

    /** How far before the stored mail cursor a mail search starts (SyncService), so nothing at the edge is missed. */
    const val MAIL_OVERLAP_MS = 60_000L

    /**
     * Whether the mail cursor must be written now. Besides [due]: once more as soon as the search overlap has passed
     * since the last poll that read new mail. Otherwise a restart within [MAX_AGE_MS] would search from a cursor that
     * still covers that mail and offer its codes again (the list of mails already read is kept in memory only).
     * @param lastMailAt the last poll that read new mail, 0 if none
     */
    fun mailCursorDue(now: Long, writtenAt: Long, readMail: Boolean, lastMailAt: Long): Boolean =
        due(now, writtenAt, readMail) ||
            (lastMailAt > 0 && writtenAt < lastMailAt + MAIL_OVERLAP_MS && now >= lastMailAt + MAIL_OVERLAP_MS)
}

/**
 * Connection to the paired PC as the main screen shows it: time of the last answer and the last error. Current in
 * memory after every long poll; [synced] and [failed] return what has to be written to SharedPreferences, or null.
 * The screen calls the PC connected while the last answer is younger than [CONNECTED_MS], so a value written up to
 * [PersistPolicy.MAX_AGE_MS] ago only matters after the process was restarted, and then the link has to be
 * established again anyway.
 */
class PcLinkBook(lastSync: Long, lastError: String) {
    /** What to write: null fields stay as they are. */
    data class Write(val lastSync: Long?, val lastError: String?)

    /** Whether the main screen shows the PC as connected at [now], leaving errors aside. */
    fun connected(now: Long): Boolean = connected(lastSync, now)

    var lastSync = lastSync
        private set
    var lastError = lastError
        private set

    private var writtenSync = lastSync
    private var writtenError = lastError

    /** The PC answered at [now]. */
    fun synced(now: Long): Write? {
        lastSync = now
        lastError = ""
        // The link came back (or the error was cleared): written at once, otherwise at most every few minutes
        val errorCleared = writtenError.isNotEmpty()
        if (!PersistPolicy.due(now, writtenSync, errorCleared)) return null
        writtenSync = now
        writtenError = ""
        return Write(now, if (errorCleared) "" else null)
    }

    /** The PC could not be reached, or an SMS could not be forwarded; a repeated error is not written again. */
    fun failed(error: String): Write? {
        lastError = error
        if (error == writtenError) return null
        writtenError = error
        return Write(null, error)
    }

    companion object {
        /** The PC counts as connected for this long after its last answer (a long poll ends every 45 s). */
        const val CONNECTED_MS = 90_000L

        fun connected(lastSync: Long, now: Long): Boolean = lastSync > 0 && now - lastSync < CONNECTED_MS
    }
}

/**
 * Time budget of the SMS receiver: the system allows a broadcast receiver about 10 s, also with goAsync(), and
 * the code is already on the phone before anything is forwarded to the PC.
 */
object SmsBudget {
    /** Everything (finding the code, then forwarding) ends within this time after the SMS arrived. */
    const val TOTAL_MS = 9_000L
    const val CONNECT_MS = 3_000
    const val READ_MS = 5_000

    /** Below this a forward is not started: it could not finish. */
    const val MIN_FORWARD_MS = 1_000L

    /** Connect and read timeouts for a forward with [remainingMs] of the budget left, or null to skip it. */
    fun forwardTimeouts(remainingMs: Long): Pair<Int, Int>? {
        if (remainingMs < MIN_FORWARD_MS) return null
        val connect = minOf(CONNECT_MS.toLong(), remainingMs / 2).toInt()
        val read = minOf(READ_MS.toLong(), remainingMs - connect).toInt()
        return connect to read
    }
}
