package click.henrik.codeautofill

/**
 * Keeps each account's sign-in (the AppAuth AuthState as JSON) and its "sign in again" flag.
 *
 * Every sign-in and sign-out bumps the account's generation. A background poll remembers the generation it started
 * with and may only write back while it is unchanged, so a poll that is still running when the user signs out can
 * never bring the account back, and an old poll cannot overwrite or expire a fresh sign-in.
 * The JSON is written only when it actually changed (normally only after a token refresh), and reads come from
 * memory, so a poll every few seconds does not touch the Keystore or flash.
 *
 * Generations live in memory only: a poll cannot outlive the process it runs in.
 * Plain JVM code over [Store], so these rules are unit-tested without a device (AuthPersistTest).
 */
class AuthPersist(private val store: Store) {

    interface Store {
        fun load(name: String): String?
        fun save(name: String, json: String)
        fun delete(name: String)
        fun needsReauth(name: String): Boolean
        fun setNeedsReauth(name: String, value: Boolean)
    }

    /** What a poll saw when it started. */
    data class Snapshot(val generation: Long, val json: String?)

    private val generations = HashMap<String, Long>()

    /** Last known JSON per account; a key with a null value means "loaded, no account". */
    private val cache = HashMap<String, String?>()

    @Synchronized
    fun generation(name: String): Long = generations[name] ?: 0L

    @Synchronized
    fun read(name: String): Snapshot = Snapshot(generation(name), json(name))

    @Synchronized
    fun needsReauth(name: String): Boolean = json(name) != null && store.needsReauth(name)

    /** New sign-in: replaces whatever was stored and clears the "sign in again" flag. */
    @Synchronized
    fun signIn(name: String, json: String) {
        bump(name)
        store.save(name, json)
        cache[name] = json
        store.setNeedsReauth(name, false)
    }

    /**
     * Sign-out: deletes the account. Polls that started before can no longer write it back.
     * @return the JSON that was stored, so the caller can revoke its tokens
     */
    @Synchronized
    fun signOut(name: String): String? {
        val old = json(name)
        bump(name)
        store.delete(name)
        cache[name] = null
        store.setNeedsReauth(name, false)
        return old
    }

    /**
     * Saves [after] if it differs from [before] and the account was neither signed out nor replaced since
     * [generation] was read.
     * @return true if it was written
     */
    @Synchronized
    fun saveIfChanged(name: String, generation: Long, before: String, after: String): Boolean {
        if (after == before || generation != generation(name) || json(name) == null) return false
        store.save(name, after)
        cache[name] = after
        return true
    }

    /**
     * Marks the account as "sign in again" unless it was signed out or replaced since [generation] was read.
     * @return true only when the flag was newly set, so the notification is posted once
     */
    @Synchronized
    fun markNeedsReauth(name: String, generation: Long): Boolean {
        if (generation != generation(name) || json(name) == null || store.needsReauth(name)) return false
        store.setNeedsReauth(name, true)
        return true
    }

    /** The stored JSON, or null without an account. Read from the store once, then the same String until it changes. */
    @Synchronized
    fun json(name: String): String? =
        if (cache.containsKey(name)) cache[name] else store.load(name).also { cache[name] = it }

    private fun bump(name: String) {
        generations[name] = generation(name) + 1
    }
}
