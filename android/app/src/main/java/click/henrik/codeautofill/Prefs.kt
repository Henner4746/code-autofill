package click.henrik.codeautofill

import android.content.Context
import click.henrik.codeautofill.core.LinkWrite
import click.henrik.codeautofill.core.PcAddress
import click.henrik.codeautofill.core.PcException
import click.henrik.codeautofill.core.PcLinkBook

class Prefs(ctx: Context) {
    private val p = ctx.applicationContext.getSharedPreferences("settings", Context.MODE_PRIVATE)

    var url: String
        get() = p.getString("url", "") ?: ""
        set(v) = p.edit().putString("url", v.trim().trimEnd('/')).apply()

    var token: String
        get() = p.getString("token", "") ?: ""
        set(v) = p.edit().putString("token", v.trim()).apply()

    /** Put new codes on the clipboard automatically (Gboard then shows them above the keyboard). */
    var clipboard: Boolean
        get() = p.getBoolean("clipboard", true)
        set(v) = p.edit().putBoolean("clipboard", v).apply()

    /** Look for a new version on GitHub once a day (only builds signed with the release key, see [Updates]). */
    var updateAuto: Boolean
        get() = p.getBoolean("updateAuto", true)
        set(v) = p.edit().putBoolean("updateAuto", v).apply()

    /** Time of the last answer of the paired PC as last written; current in memory: [PcLink]. */
    val lastSync: Long get() = p.getLong("lastSync", 0)

    /** Last error of the PC connection as last written; current in memory: [PcLink]. */
    val lastError: String get() = p.getString("lastError", "") ?: ""

    /** Writes what [PcLinkBook] decided must survive a restart, in one apply. */
    fun writeLink(w: LinkWrite) {
        val e = p.edit()
        w.lastSync?.let { e.putLong("lastSync", it) }
        w.lastError?.let { e.putString("lastError", it) }
        e.apply()
    }

    /**
     * The SMS permission was requested at least once. Not a user setting: it tells "never asked" apart from
     * "blocked" (both report no rationale), so the restricted-settings helper is not shown before the first tap.
     */
    var smsAsked: Boolean
        get() = p.getBoolean("smsAsked", false)
        set(v) = p.edit().putBoolean("smsAsked", v).apply()

    /** Paired with a PC (optional): only needed to get SMS codes in Chrome on the PC as well. */
    val configured get() = url.isNotEmpty() && token.isNotEmpty()

    /** Address and token of the paired PC, or null when not paired. */
    val address: PcAddress?
        get() {
            val u = url
            val t = token
            return if (u.isNotEmpty() && t.isNotEmpty()) PcAddress(u, t) else null
        }

    /** Own OAuth client ID (e.g. a personal Google project) instead of the built-in one; empty = built-in. */
    fun clientIdOverride(p: Provider): String = p_.getString("clientId_${p.id}", "") ?: ""
    fun setClientIdOverride(p: Provider, v: String) = p_.edit().putString("clientId_${p.id}", v.trim()).apply()

    /** Time (ms) from which new mail of this account is read. */
    fun mailCursor(p: Provider): Long = p_.getLong("cursor_${p.id}", 0)
    fun setMailCursor(p: Provider, v: Long) = p_.edit().putLong("cursor_${p.id}", v).apply()

    /** Gmail history ID to continue from (history.list); empty = search by time first. */
    var gmailHistoryId: String
        get() = p.getString("gmailHistoryId", "") ?: ""
        set(v) = p.edit().putString("gmailHistoryId", v).apply()

    /** Forgets where reading this account's mail stopped (after sign-out or a new sign-in). */
    fun resetMailState(p: Provider) {
        val e = p_.edit().remove("cursor_${p.id}")
        if (p == Provider.GOOGLE) e.remove("gmailHistoryId")
        e.apply()
    }

    /** Sign-in expired or was revoked: polling for this account stops until the user signs in again. */
    fun needsReauth(accountId: String): Boolean = p_.getBoolean("needsReauth_$accountId", false)
    fun setNeedsReauth(accountId: String, v: Boolean) = p_.edit().putBoolean("needsReauth_$accountId", v).apply()

    private val p_ get() = p
}

/**
 * The connection to the paired PC as the main screen shows it, shared by the PC loop, the SMS receiver and the
 * screen (one process). Read from the settings once, then kept in memory; see [PcLinkBook] for what is written.
 */
object PcLink {
    private var book: PcLinkBook? = null

    @Synchronized
    private fun book(ctx: Context): PcLinkBook = book ?: Prefs(ctx).let { PcLinkBook(it.lastSync, it.lastError) }.also { book = it }

    @Synchronized
    fun lastSync(ctx: Context): Long = book(ctx).lastSync()

    @Synchronized
    fun lastError(ctx: Context): String = book(ctx).lastError()

    /**
     * The PC answered. Written under the lock, so the settings never end up older than a later decision. The main
     * screen is told only when what it shows changes: the link came back or an error was cleared.
     */
    fun synced(ctx: Context, now: Long = System.currentTimeMillis()) {
        val shownChanges = synchronized(this) {
            val b = book(ctx)
            val changes = !b.connected(now) || b.lastError().isNotEmpty()
            b.synced(now)?.let { Prefs(ctx).writeLink(it) }
            changes
        }
        if (shownChanges) StatusEvents.changed()
    }

    /** The PC could not be reached, or an SMS could not be forwarded to it. */
    fun failed(ctx: Context, error: String) {
        val shownChanges = synchronized(this) {
            val b = book(ctx)
            val changes = b.lastError() != error
            b.failed(error)?.let { Prefs(ctx).writeLink(it) }
            changes
        }
        if (shownChanges) StatusEvents.changed()
    }
}

/** The text shown for a failed request to the paired PC (the companion's error codes in the app's language). */
fun pcErrorText(ctx: Context, e: PcException): String = when (e) {
    is PcException.Http -> {
        val status = e.status.toInt()
        val error = e.error
        when {
            status == 401 -> ctx.getString(R.string.err_token)
            status == 403 -> ctx.getString(R.string.err_denied)
            error != null -> ctx.getString(R.string.err_http_code, status, error)
            else -> ctx.getString(R.string.err_http, status)
        }
    }
    is PcException.Io -> e.reason
}
