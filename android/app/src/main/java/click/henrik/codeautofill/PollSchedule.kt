package click.henrik.codeautofill

/**
 * When to ask Gmail and Outlook for new mail. Pure and unit-tested (PollScheduleTest).
 *
 * Mail is polled mostly in bursts: when a code is about to be needed (an OTP field asks for autofill, the app is
 * opened, its notification is tapped) every [BURST_INTERVAL_MS] for [BURST_WINDOW_MS]. A burst runs its full
 * window even after a code arrived, because a second code (a resend, the next login step) often follows.
 * Outside a burst mail is polled only while the screen is on, every [IDLE_INTERVAL_MS]; with the screen off and
 * no burst it is not polled at all.
 */
object PollSchedule {
    const val BURST_INTERVAL_MS = 3_000L
    const val BURST_WINDOW_MS = 2 * 60_000L
    // 20 s with the screen on: a code mail shows up in the keyboard strip quickly even when no
    // code field triggered a burst (one small HTTPS request; negligible next to the lit screen)
    const val IDLE_INTERVAL_MS = 20_000L

    /** How long to wait before deciding again when nothing is due (screen off without a burst). */
    const val RECHECK_MS = IDLE_INTERVAL_MS

    /** What the mail loop does next: poll now, or wait [waitMs] and ask again. */
    data class Plan(val pollNow: Boolean, val waitMs: Long)

    /** End of the burst for a trigger at [now]. A running burst is extended, never shortened. */
    fun burstUntil(now: Long, current: Long): Long = maxOf(current, now + BURST_WINDOW_MS)

    fun inBurst(now: Long, burstUntil: Long): Boolean = now < burstUntil

    /** Time between two polls right now, or null when mail is not polled (screen off and no burst). */
    fun interval(now: Long, burstUntil: Long, screenOn: Boolean): Long? = when {
        inBurst(now, burstUntil) -> BURST_INTERVAL_MS
        screenOn -> IDLE_INTERVAL_MS
        else -> null
    }

    /**
     * @param lastPoll start of the last poll, 0 if there was none yet
     * @param burstUntil end of the current burst, 0 if there was none
     */
    fun plan(now: Long, lastPoll: Long, burstUntil: Long, screenOn: Boolean): Plan {
        val interval = interval(now, burstUntil, screenOn) ?: return Plan(false, RECHECK_MS)
        val elapsed = now - lastPoll
        // Never polled, due, or the clock went backwards: poll now
        if (lastPoll <= 0 || elapsed < 0 || elapsed >= interval) return Plan(true, 0)
        return Plan(false, interval - elapsed)
    }
}
