package click.henrik.codeautofill

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class UpdateGateTest {
    private val release = "release certificate".toByteArray()
    private val releaseSha = UpdateGate.sha256Hex(release)
    private val other = "debug or F-Droid certificate".toByteArray()

    @Test
    fun onlyTheReleaseCertificateUpdates() {
        assertTrue(UpdateGate.allows(updaterBuild = true, debuggable = false, signers = listOf(release), releaseSha256 = releaseSha))
        // Upper-case digest as keytool prints it
        assertTrue(UpdateGate.allows(true, false, listOf(release), releaseSha.uppercase()))
        // F-Droid's or a debug key
        assertFalse(UpdateGate.allows(true, false, listOf(other), releaseSha))
        // Unknown signature, several signers
        assertFalse(UpdateGate.allows(true, false, emptyList(), releaseSha))
        assertFalse(UpdateGate.allows(true, false, listOf(release, other), releaseSha))
    }

    @Test
    fun buildFlagAndDebuggableTurnItOff() {
        // The F-Droid recipe builds with -Pcodehop.updater=false
        assertFalse(UpdateGate.allows(updaterBuild = false, debuggable = false, signers = listOf(release), releaseSha256 = releaseSha))
        // A debuggable build with the release key (never published) does not update either
        assertFalse(UpdateGate.allows(updaterBuild = true, debuggable = true, signers = listOf(release), releaseSha256 = releaseSha))
    }

    @Test
    fun releaseDigestIsTheOnePinnedForFDroid() {
        assertEquals(64, UpdateGate.RELEASE_CERT_SHA256.length)
        assertTrue(UpdateGate.RELEASE_CERT_SHA256.all { it in '0'..'9' || it in 'a'..'f' })
        val yml = java.io.File("../../store/fdroid/click.henrik.codeautofill.yml")
        if (yml.isFile) {
            val pinned = yml.readLines().first { it.startsWith("AllowedAPKSigningKeys:") }.substringAfter(':').trim()
            assertEquals(pinned, UpdateGate.RELEASE_CERT_SHA256)
        }
    }

    @Test
    fun sha256Hex() {
        assertEquals("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", UpdateGate.sha256Hex(ByteArray(0)))
    }

    @Test
    fun firstStartSchedulesAllThreeJobs() {
        assertEquals(listOf(UpdateJobs.FIRST, UpdateJobs.DAILY, UpdateJobs.FALLBACK), UpdateJobs.toSchedule(emptySet(), afterInstall = true))
    }

    @Test
    fun laterStartsKeepThePeriodicJobs() {
        val pending = setOf(UpdateJobs.DAILY, UpdateJobs.FALLBACK)
        // Scheduling a periodic job again would start its period over
        assertEquals(emptyList<Int>(), UpdateJobs.toSchedule(pending, afterInstall = false))
        // Only what is missing, e.g. after "Check automatically" was turned off and on again
        assertEquals(listOf(UpdateJobs.FALLBACK), UpdateJobs.toSchedule(setOf(UpdateJobs.DAILY, 1), afterInstall = false))
        // After an update the one-off check comes back, the periodic ones stay
        assertEquals(listOf(UpdateJobs.FIRST), UpdateJobs.toSchedule(pending + UpdateJobs.FIRST, afterInstall = true))
    }

    @Test
    fun jobIds() {
        assertNull(UpdateJobs.of(1))
        assertEquals(3, UpdateJobs.ALL.map { UpdateJobs.of(it) }.toSet().size)
    }
}
