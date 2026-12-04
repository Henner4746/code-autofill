package click.henrik.codeautofill

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class AuthPersistTest {
    private class FakeStore : AuthPersist.Store {
        val data = HashMap<String, String>()
        val reauth = HashMap<String, Boolean>()
        var loads = 0
        var saves = 0

        override fun load(name: String): String? {
            loads++
            return data[name]
        }

        override fun save(name: String, json: String) {
            saves++
            data[name] = json
        }

        override fun delete(name: String) {
            data.remove(name)
        }

        override fun needsReauth(name: String) = reauth[name] ?: false
        override fun setNeedsReauth(name: String, value: Boolean) {
            reauth[name] = value
        }
    }

    private val store = FakeStore()
    private val persist = AuthPersist(store)

    private fun signedIn(json: String = """{"refreshToken":"r1"}"""): AuthPersist.Snapshot {
        persist.signIn("google", json)
        store.saves = 0
        return persist.read("google")
    }

    @Test
    fun unchangedStateIsNotWritten() {
        val snap = signedIn()
        assertFalse(persist.saveIfChanged("google", snap.generation, snap.json!!, snap.json!!))
        assertEquals(0, store.saves)
    }

    @Test
    fun changedStateIsWrittenOnce() {
        val snap = signedIn()
        val refreshed = """{"refreshToken":"r2"}"""
        assertTrue(persist.saveIfChanged("google", snap.generation, snap.json!!, refreshed))
        assertEquals(1, store.saves)
        assertEquals(refreshed, store.data["google"])
        assertEquals(refreshed, persist.read("google").json)
    }

    @Test
    fun signOutDuringAPollDoesNotResurrectTheAccount() {
        val snap = signedIn()
        // The poll is refreshing tokens while the user taps "Sign out"
        assertEquals(snap.json, persist.signOut("google"))
        assertFalse(persist.saveIfChanged("google", snap.generation, snap.json!!, """{"refreshToken":"r2"}"""))
        assertNull(store.data["google"])
        assertNull(persist.read("google").json)
        assertEquals(0, store.saves)
    }

    @Test
    fun anOldPollCannotOverwriteANewSignIn() {
        val old = signedIn()
        persist.signOut("google")
        persist.signIn("google", """{"refreshToken":"new"}""")
        assertFalse(persist.saveIfChanged("google", old.generation, old.json!!, """{"refreshToken":"stale"}"""))
        assertEquals("""{"refreshToken":"new"}""", store.data["google"])
        assertFalse(persist.markNeedsReauth("google", old.generation))
        assertFalse(persist.needsReauth("google"))
    }

    @Test
    fun needsReauthIsSetOnceAndClearedBySignIn() {
        val snap = signedIn()
        assertTrue(persist.markNeedsReauth("google", snap.generation))
        assertFalse("notification only once", persist.markNeedsReauth("google", snap.generation))
        assertTrue(persist.needsReauth("google"))

        persist.signIn("google", """{"refreshToken":"r3"}""")
        assertFalse(persist.needsReauth("google"))
    }

    @Test
    fun signOutClearsNeedsReauthAndASignedOutAccountCannotBeMarked() {
        val snap = signedIn()
        persist.markNeedsReauth("google", snap.generation)
        persist.signOut("google")
        assertFalse(persist.needsReauth("google"))
        assertFalse(store.reauth["google"]!!)
        assertFalse(persist.markNeedsReauth("google", persist.generation("google")))
    }

    @Test
    fun readsComeFromMemory() {
        store.data["microsoft"] = """{"refreshToken":"m"}"""
        repeat(20) { persist.read("microsoft") }
        assertEquals(1, store.loads)
        // A missing account is cached as missing too
        repeat(5) { assertNull(persist.read("nobody").json) }
        assertEquals(2, store.loads)
    }

    @Test
    fun accountsAreIndependent() {
        val g = signedIn()
        persist.signIn("microsoft", """{"refreshToken":"m"}""")
        persist.signOut("microsoft")
        assertTrue(persist.saveIfChanged("google", g.generation, g.json!!, """{"refreshToken":"r2"}"""))
    }
}
