package click.henrik.codeautofill

import android.content.Context

class Prefs(ctx: Context) {
    private val p = ctx.applicationContext.getSharedPreferences("settings", Context.MODE_PRIVATE)

    var url: String
        get() = p.getString("url", "") ?: ""
        set(v) = p.edit().putString("url", v.trim().trimEnd('/')).apply()

    var token: String
        get() = p.getString("token", "") ?: ""
        set(v) = p.edit().putString("token", v.trim()).apply()

    /** Neue Codes automatisch in die Zwischenablage legen (Gboard zeigt sie dann über der Tastatur). */
    var clipboard: Boolean
        get() = p.getBoolean("clipboard", true)
        set(v) = p.edit().putBoolean("clipboard", v).apply()

    var lastSync: Long
        get() = p.getLong("lastSync", 0)
        set(v) = p.edit().putLong("lastSync", v).apply()

    var lastError: String
        get() = p.getString("lastError", "") ?: ""
        set(v) = p.edit().putString("lastError", v).apply()

    /**
     * The PC answered: [lastSync] and a cleared [lastError] in one write. Called after every long poll, so the
     * error is only touched when there was one (each apply wakes the SharedPreferences writer thread).
     */
    fun markSynced(now: Long) {
        val e = p.edit().putLong("lastSync", now)
        if (lastError.isNotEmpty()) e.putString("lastError", "")
        e.apply()
    }

    /**
     * The SMS permission was requested at least once. Not a user setting: it tells "never asked" apart from
     * "blocked" (both report no rationale), so the restricted-settings helper is not shown before the first tap.
     */
    var smsAsked: Boolean
        get() = p.getBoolean("smsAsked", false)
        set(v) = p.edit().putBoolean("smsAsked", v).apply()

    /** PC-Kopplung (optional): nur nötig, um SMS-Codes auch im Chrome am PC zu haben */
    val configured get() = url.isNotEmpty() && token.isNotEmpty()

    /** Eigene OAuth-Client-ID (z. B. persönliches Google-Projekt) statt der eingebauten */
    fun clientIdOverride(p: Provider): String = p_.getString("clientId_${p.id}", "") ?: ""
    fun setClientIdOverride(p: Provider, v: String) = p_.edit().putString("clientId_${p.id}", v.trim()).apply()

    /** Ab wann (ms) neue Mails dieses Kontos gelesen werden */
    fun mailCursor(p: Provider): Long = p_.getLong("cursor_${p.id}", 0)
    fun setMailCursor(p: Provider, v: Long) = p_.edit().putLong("cursor_${p.id}", v).apply()

    /** Gmail history ID to continue from (history.list); empty = search by time first */
    var gmailHistoryId: String
        get() = p.getString("gmailHistoryId", "") ?: ""
        set(v) = p.edit().putString("gmailHistoryId", v).apply()

    /** Forgets where reading this account's mail stopped (after sign-out or a new sign-in). */
    fun resetMailState(p: Provider) {
        val e = p_.edit().remove("cursor_${p.id}")
        if (p == Provider.GOOGLE) e.remove("gmailHistoryId")
        e.apply()
    }

    /** Sign-in expired or was revoked: polling for this account stops until the user signs in again */
    fun needsReauth(accountId: String): Boolean = p_.getBoolean("needsReauth_$accountId", false)
    fun setNeedsReauth(accountId: String, v: Boolean) = p_.edit().putBoolean("needsReauth_$accountId", v).apply()

    private val p_ get() = p
}
