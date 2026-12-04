package click.henrik.codeautofill

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PersistableBundle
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
    /** Sender trust (see [Policy]); only TRUSTED, non-finance codes are copied or suggested without a tap. */
    val trust: Trust,
    /** From a bank or payment service, or worded as a TAN / payment approval. */
    val finance: Boolean,
) {
    /** Where the code came from: SMS, Gmail or Outlook. */
    val sourceName: String
        get() = when (source) { "sms" -> "SMS"; "gmail" -> "Gmail"; "outlook" -> "Outlook"; else -> source }

    /** The service, or the sender's display name if the service is not known. */
    val displayName: String
        get() = service ?: from.substringBefore('<').trim().ifEmpty { "Code" }

    val label: String
        get() = "$displayName · $sourceName"

    companion object {
        /** Code sent by the paired PC (companion API); trust follows the companion's own decision. */
        fun fromJson(o: JSONObject, services: Services): Code {
            fun str(key: String) = o.optString(key).takeIf { it.isNotEmpty() && it != "null" }
            val v = Policy.classifyCompanion(
                services,
                autoSubmit = o.optBoolean("autoSubmit", false),
                spam = o.optBoolean("spam", false),
                verified = if (o.has("verified") && !o.isNull("verified")) o.optBoolean("verified") else null,
                serviceId = str("serviceId"),
                preview = str("preview"),
            )
            return Code(
                id = o.getString("id"),
                code = o.getString("code"),
                source = o.optString("source", "sms"),
                service = str("serviceName"),
                from = o.optString("from", ""),
                receivedAt = o.optLong("receivedAt", System.currentTimeMillis()),
                expiresAt = o.optLong("expiresAt", System.currentTimeMillis() + 10 * 60_000),
                trust = v.trust,
                finance = v.finance,
            )
        }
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

    /**
     * Codes for the keyboard strip: younger than 3 minutes, and only trusted, non-finance ones
     * (spam, unverified and bank/TAN codes are never suggested without a tap).
     */
    fun fresh(): List<Code> = recent().filter { System.currentTimeMillis() - it.receivedAt < 3 * 60_000 && Policy.inlineAutofill(it) }

    /**
     * New code: notification, and for trusted, non-finance codes also the clipboard (Gboard then shows it in the
     * strip above the keyboard). Spam, unverified and bank/TAN codes are never copied without a tap.
     */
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
            if (Prefs(app).clipboard && Policy.autoCopy(c)) copy(app, c.code, c.expiresAt, silent = true)
            Notifier.showCode(app, c)
            listeners.toList().forEach { it() }
        }
    }

    /** Sequence number of the clip we set last; a scheduled clear only runs if it still matches. */
    private var lastClipSeq = 0L

    /**
     * Puts [code] on the clipboard, marked as sensitive (keyboards and the clipboard preview then
     * hide it), and clears it again when the code expires.
     *
     * The clear runs only if this is still the newest clip we set. We cannot check whether the user
     * copied something else in the meantime: since Android 10 a background app cannot read the
     * clipboard. So in the rare case that the user copies their own text after our code and before
     * the code expires, that text is cleared too. We accept this small risk because a code left on
     * the clipboard for hours is the bigger one. If the process dies first, the clip is not cleared.
     */
    fun copy(ctx: Context, code: String, expiresAt: Long, silent: Boolean = false) {
        val cm = ctx.getSystemService(ClipboardManager::class.java) ?: return
        val clip = ClipData.newPlainText("Code", code)
        clip.description.extras = PersistableBundle().apply { putBoolean(EXTRA_IS_SENSITIVE, true) }
        cm.setPrimaryClip(clip)
        if (!silent) android.widget.Toast.makeText(ctx, ctx.getString(R.string.copied, code), android.widget.Toast.LENGTH_SHORT).show()

        val seq = synchronized(this) { ++lastClipSeq }
        val app = ctx.applicationContext
        main.postDelayed({
            if (synchronized(this) { lastClipSeq == seq }) {
                runCatching { app.getSystemService(ClipboardManager::class.java)?.clearPrimaryClip() }
            }
        }, (expiresAt - System.currentTimeMillis()).coerceAtLeast(0))
    }

    /** ClipDescription.EXTRA_IS_SENSITIVE exists from API 33; older versions honour the same literal key. */
    private val EXTRA_IS_SENSITIVE =
        if (Build.VERSION.SDK_INT >= 33) ClipDescription.EXTRA_IS_SENSITIVE else "android.content.extra.IS_SENSITIVE"

    fun listen(l: () -> Unit) = synchronized(this) { listeners.add(l) }
    fun unlisten(l: () -> Unit) = synchronized(this) { listeners.remove(l) }
}
