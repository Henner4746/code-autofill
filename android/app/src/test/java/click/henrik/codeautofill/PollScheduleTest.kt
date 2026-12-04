package click.henrik.codeautofill

import click.henrik.codeautofill.PollSchedule.BURST_INTERVAL_MS
import click.henrik.codeautofill.PollSchedule.BURST_WINDOW_MS
import click.henrik.codeautofill.PollSchedule.IDLE_INTERVAL_MS
import click.henrik.codeautofill.PollSchedule.RECHECK_MS
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PollScheduleTest {
    private val t0 = 1_800_000_000_000L

    /**
     * Runs the mail loop's decisions from [from] to [to] and returns the times it polled.
     * [wakes] end a wait early, as SyncService.burst() does.
     */
    private fun simulate(
        from: Long,
        to: Long,
        burstUntil: (Long) -> Long,
        screenOn: (Long) -> Boolean,
        wakes: List<Long> = emptyList(),
    ): List<Long> {
        val polls = mutableListOf<Long>()
        var now = from
        var lastPoll = 0L
        while (now < to) {
            val plan = PollSchedule.plan(now, lastPoll, burstUntil(now), screenOn(now))
            if (plan.pollNow) {
                polls += now
                lastPoll = now
            } else {
                assertTrue("wait must be positive", plan.waitMs > 0)
                now = minOf(now + plan.waitMs, wakes.firstOrNull { it > now } ?: Long.MAX_VALUE)
            }
        }
        return polls
    }

    @Test
    fun idleWithScreenOnPollsEvery20Seconds() {
        assertEquals(PollSchedule.Plan(true, 0), PollSchedule.plan(t0, 0, 0, screenOn = true))
        assertEquals(PollSchedule.Plan(false, 10_000), PollSchedule.plan(t0 + 10_000, t0, 0, screenOn = true))
        assertTrue(PollSchedule.plan(t0 + IDLE_INTERVAL_MS, t0, 0, screenOn = true).pollNow)

        val polls = simulate(t0, t0 + 10 * 60_000, { 0L }, { true })
        assertEquals(30, polls.size) // 0, 20, 40, ... 580 s
        polls.zipWithNext().forEach { (a, b) -> assertEquals(IDLE_INTERVAL_MS, b - a) }
    }

    @Test
    fun screenOffWithoutBurstNeverPolls() {
        assertEquals(PollSchedule.Plan(false, RECHECK_MS), PollSchedule.plan(t0, 0, 0, screenOn = false))
        assertTrue(simulate(t0, t0 + 60 * 60_000, { 0L }, { false }).isEmpty())
    }

    @Test
    fun burstPollsEvery3SecondsForItsFullWindow() {
        val until = PollSchedule.burstUntil(t0, 0)
        assertEquals(t0 + BURST_WINDOW_MS, until)
        // A burst starts with a poll right away, even if the last idle poll was only seconds ago
        assertTrue(PollSchedule.plan(t0, t0 - 10_000, until, screenOn = true).pollNow)
        assertEquals(PollSchedule.Plan(false, 2_000), PollSchedule.plan(t0 + 1_000, t0, until, screenOn = true))

        val polls = simulate(t0, until, { until }, { true })
        assertEquals((BURST_WINDOW_MS / BURST_INTERVAL_MS).toInt(), polls.size)
        polls.zipWithNext().forEach { (a, b) -> assertEquals(BURST_INTERVAL_MS, b - a) }
        // Still bursting just before the end: finding a code does not end it, only the window does
        assertEquals(BURST_INTERVAL_MS, PollSchedule.interval(until - 1, until, screenOn = true))
        assertEquals(IDLE_INTERVAL_MS, PollSchedule.interval(until, until, screenOn = true))
    }

    @Test
    fun burstAlsoPollsWithTheScreenOff() {
        val until = PollSchedule.burstUntil(t0, 0)
        assertEquals(BURST_INTERVAL_MS, PollSchedule.interval(t0, until, screenOn = false))
        val polls = simulate(t0, t0 + 10 * 60_000, { until }, { false })
        assertEquals(40, polls.size)
        assertTrue(polls.all { it < until })
    }

    @Test
    fun aNewTriggerExtendsButNeverShortensTheBurst() {
        val first = PollSchedule.burstUntil(t0, 0)
        assertEquals(t0 + 60_000 + BURST_WINDOW_MS, PollSchedule.burstUntil(t0 + 60_000, first))
        assertEquals(first + 5_000, PollSchedule.burstUntil(t0 - 30_000, first + 5_000))
        assertFalse(PollSchedule.inBurst(first, first))
        assertTrue(PollSchedule.inBurst(first - 1, first))
    }

    @Test
    fun burstsAddFastPollsOnTopOfTheIdleRhythm() {
        // Screen on all hour, two logins: 2 bursts of 40 polls, the rest at 20 s
        val bursts = listOf(t0 + 10 * 60_000, t0 + 40 * 60_000)
        val burstUntil = { now: Long -> bursts.filter { it <= now }.maxOfOrNull { PollSchedule.burstUntil(it, 0) } ?: 0L }
        val polls = simulate(t0, t0 + 60 * 60_000, burstUntil, { true }, wakes = bursts)
        val inBurst = polls.count { p -> bursts.any { p >= it && p < it + BURST_WINDOW_MS } }
        assertEquals(80, inBurst)
        assertTrue("idle polls: ${polls.size - inBurst}", polls.size - inBurst <= 3 * 56)
    }

    @Test
    fun clockGoingBackwardsPollsInsteadOfWaitingForever() {
        assertTrue(PollSchedule.plan(t0, t0 + 3_600_000, 0, screenOn = true).pollNow)
    }
}
