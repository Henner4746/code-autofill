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

    /** PC-Kopplung (optional): nur nötig, um SMS-Codes auch im Chrome am PC zu haben */
    val configured get() = url.isNotEmpty() && token.isNotEmpty()

    /** Eigene OAuth-Client-ID (z. B. persönliches Google-Projekt) statt der eingebauten */
    fun clientIdOverride(p: Provider): String = p_.getString("clientId_${p.id}", "") ?: ""
    fun setClientIdOverride(p: Provider, v: String) = p_.edit().putString("clientId_${p.id}", v.trim()).apply()

    /** Ab wann (ms) neue Mails dieses Kontos gelesen werden */
    fun mailCursor(p: Provider): Long = p_.getLong("cursor_${p.id}", 0)
    fun setMailCursor(p: Provider, v: Long) = p_.edit().putLong("cursor_${p.id}", v).apply()

    private val p_ get() = p
}
