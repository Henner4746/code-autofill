package click.henrik.codeautofill

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.os.Handler
import android.os.Looper
import org.json.JSONObject

/** Ein empfangener Einmal-Code (nur im Arbeitsspeicher, verfällt nach 10 Minuten). */
data class Code(
    val id: String,
    val code: String,
    val source: String,
    val service: String?,
    val from: String,
    val receivedAt: Long,
    val expiresAt: Long,
) {
    val label: String
        get() {
            val src = when (source) { "sms" -> "SMS"; "gmail" -> "Gmail"; "outlook" -> "Outlook"; else -> source }
            return "${service ?: from.substringBefore('<').trim().ifEmpty { "Code" }} · $src"
        }

    companion object {
        fun fromJson(o: JSONObject) = Code(
            id = o.getString("id"),
            code = o.getString("code"),
            source = o.optString("source", "sms"),
            service = o.optString("serviceName").takeIf { it.isNotEmpty() && it != "null" },
            from = o.optString("from", ""),
            receivedAt = o.optLong("receivedAt", System.currentTimeMillis()),
            expiresAt = o.optLong("expiresAt", System.currentTimeMillis() + 10 * 60_000),
        )
    }
}

object CodeRepo {
    private val codes = LinkedHashMap<String, Code>()
    private val listeners = mutableSetOf<() -> Unit>()
    private val main = Handler(Looper.getMainLooper())

    @Synchronized
    fun recent(): List<Code> {
        val now = System.currentTimeMillis()
        codes.values.removeAll { it.expiresAt < now }
        return codes.values.sortedByDescending { it.receivedAt }
    }

    /** Fresh = jünger als 3 Minuten – nur solche Codes landen in der Tastaturleiste. */
    fun fresh(): List<Code> = recent().filter { System.currentTimeMillis() - it.receivedAt < 3 * 60_000 }

    /** Neuer Code: in die Zwischenablage (Gboard zeigt ihn dann in der Leiste über der Tastatur) + Benachrichtigung. */
    fun add(ctx: Context, c: Code) {
        synchronized(this) {
            if (codes.containsKey(c.id)) return
            // gleicher Code über zwei Wege (SMS + Server) -> nur einmal
            if (codes.values.any { it.code == c.code && kotlin.math.abs(it.receivedAt - c.receivedAt) < 120_000 }) return
            if (c.expiresAt < System.currentTimeMillis()) return
            codes[c.id] = c
        }
        val app = ctx.applicationContext
        main.post {
            if (Prefs(app).clipboard) copy(app, c.code, silent = true)
            Notifier.showCode(app, c)
            listeners.toList().forEach { it() }
        }
    }

    fun copy(ctx: Context, code: String, silent: Boolean = false) {
        val cm = ctx.getSystemService(ClipboardManager::class.java) ?: return
        cm.setPrimaryClip(ClipData.newPlainText("Code", code))
        if (!silent) android.widget.Toast.makeText(ctx, ctx.getString(R.string.copied, code), android.widget.Toast.LENGTH_SHORT).show()
    }

    fun listen(l: () -> Unit) = synchronized(this) { listeners.add(l) }
    fun unlisten(l: () -> Unit) = synchronized(this) { listeners.remove(l) }
}
