package click.henrik.codeautofill

import android.app.NotificationManager
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PersistableBundle
import org.json.JSONObject
import java.util.UUID
import kotlin.concurrent.thread

/** A received one-time code (kept in memory only, expires at [expiresAt], normally 10 minutes after it arrived). */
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
    /**
     * The companion's id for this code when the paired PC knows it: either the code came from the PC, or an SMS
     * found here came back from the PC after forwarding. Null for codes only this phone knows.
     */
    val pcId: String? = null,
    /** Marked used by any device (shown greyed out, no longer offered in the keyboard strip or the tile). */
    val used: Boolean = false,
    /** Local dummy code from "Send test code": never forwarded and never reported to the PC. */
    val test: Boolean = false,
) {
    /** Where the code came from: SMS, Gmail or Outlook. */
    val sourceName: String
        get() = when (source) {
            "sms" -> "SMS"
            "gmail" -> "Gmail"
            "outlook" -> "Outlook"
            SOURCE_TEST -> "Codehop"
            else -> source
        }

    /** The service, or the sender's display name if the service is not known. */
    val displayName: String
        get() = service ?: from.substringBefore('<').trim().ifEmpty { "Code" }

    val label: String
        get() = "$displayName · $sourceName"

    /** "just now" or "3 min ago". */
    fun ageText(ctx: Context, now: Long = System.currentTimeMillis()): String {
        val minutes = ((now - receivedAt) / 60_000).toInt()
        return if (minutes < 1) ctx.getString(R.string.age_now) else ctx.resources.getQuantityString(R.plurals.age_minutes, minutes, minutes)
    }

    companion object {
        const val SOURCE_TEST = "test"

        /** Code sent by the paired PC (companion API); trust follows the companion's own decision. */
        fun fromJson(o: JSONObject, services: Services): Code {
            fun str(key: String) = o.optString(key).takeIf { it.isNotEmpty() && it != "null" }
            val v = Policy.classifyCompanion(
                services,
                autoSubmit = o.optBoolean("autoSubmit", false),
                spam = o.optBoolean("spam", false),
                verified = if (o.has("verified") && !o.isNull("verified")) o.optBoolean("verified") else null,
                serviceId = str("serviceId"),
                financeFlag = o.optBoolean("finance", false),
            )
            val id = o.getString("id")
            return Code(
                id = id,
                code = o.getString("code"),
                source = o.optString("source", "sms"),
                service = str("serviceName"),
                from = o.optString("from", ""),
                receivedAt = o.optLong("receivedAt", System.currentTimeMillis()),
                expiresAt = o.optLong("expiresAt", System.currentTimeMillis() + 10 * 60_000),
                trust = v.trust,
                finance = v.finance,
                pcId = id,
                used = o.optBoolean("used", false),
            )
        }
    }
}

object CodeRepo {
    private val codes = LinkedHashMap<String, Code>()
    private val listeners = mutableSetOf<() -> Unit>()
    private val main = Handler(Looper.getMainLooper())

    /** PC ids this phone reported as used; their echo from the PC must not clear the clip the user just made. */
    private val selfReported = LinkedHashSet<String>()

    @Synchronized
    fun recent(): List<Code> {
        val now = System.currentTimeMillis()
        codes.values.removeAll { it.expiresAt < now }
        return codes.values.sortedByDescending { it.receivedAt }
    }

    @Synchronized
    fun get(id: String): Code? = codes[id]?.takeIf { it.expiresAt >= System.currentTimeMillis() }

    /**
     * Codes for the keyboard strip and the Quick Settings tile: younger than 3 minutes, not used yet, and only
     * trusted, non-finance ones (spam, unverified and bank/TAN codes are never suggested without a tap).
     */
    fun fresh(): List<Code> =
        recent().filter { System.currentTimeMillis() - it.receivedAt < 3 * 60_000 && !it.used && Policy.inlineAutofill(it) }

    /**
     * New code: notification, and for trusted, non-finance codes also the clipboard (Gboard then shows it in the
     * strip above the keyboard). Spam, unverified and bank/TAN codes are never copied without a tap.
     */
    fun add(ctx: Context, c: Code) {
        synchronized(this) {
            if (codes.containsKey(c.id)) return
            // The same code by two routes (e.g. SMS here and from the PC) within 2 minutes: kept once
            val twin = codes.values.firstOrNull { it.code == c.code && kotlin.math.abs(it.receivedAt - c.receivedAt) < 120_000 }
            if (twin != null) {
                // An SMS found here came back from the PC: remember the PC's id, so "used" works in both directions
                if (twin.pcId == null && c.pcId != null && !twin.test) codes[twin.id] = twin.copy(pcId = c.pcId, used = twin.used || c.used)
                return
            }
            if (c.expiresAt < System.currentTimeMillis() || c.used) return
            codes[c.id] = c
        }
        val app = ctx.applicationContext
        main.post {
            if (Prefs(app).clipboard && Policy.autoCopy(c)) copy(app, c.code, c.expiresAt, silent = true, id = c.id)
            Notifier.showCode(app, c)
            notifyListeners()
        }
    }

    /**
     * "Send test code": a local dummy code 000 000 that runs through the same path as a real one (notification,
     * clipboard, keyboard strip, tile). It is never forwarded to the PC and never reported as used.
     * A previous test code is replaced, so the button can be used again right away.
     */
    fun addTest(ctx: Context) {
        val old = synchronized(this) {
            val t = codes.values.filter { it.test }
            t.forEach { codes.remove(it.id) }
            t
        }
        val nm = ctx.getSystemService(NotificationManager::class.java)
        old.forEach { nm?.cancel(NotificationIds.forCode(it.id)) }
        val now = System.currentTimeMillis()
        add(
            ctx,
            Code(
                "test-${UUID.randomUUID()}", "000000", Code.SOURCE_TEST, ctx.getString(R.string.test_service), "Codehop",
                now, now + 10 * 60_000L, trust = Trust.TRUSTED, finance = false, test = true,
            ),
        )
    }

    /**
     * Another device (or this one, echoed back) used the code with the PC id [pcId]: grey it out, remove its
     * notification, and clear the clipboard if our last clip was this code. Unknown ids are ignored.
     */
    fun markUsed(ctx: Context, pcId: String) {
        val (c, self) = synchronized(this) {
            val old = codes.values.firstOrNull { it.pcId == pcId && !it.used } ?: return
            val updated = old.copy(used = true)
            codes[old.id] = updated
            updated to selfReported.remove(pcId)
        }
        val app = ctx.applicationContext
        main.post {
            app.getSystemService(NotificationManager::class.java)?.cancel(NotificationIds.forCode(c.id))
            if (!self) clearClipIfFrom(app, c.id)
            notifyListeners()
        }
    }

    /**
     * The user copied [c] (app, notification or tile). If the paired PC knows the code, it is told that the code
     * was used, so Chrome on the PC greys it out too. Test codes are never reported.
     */
    fun copyByUser(ctx: Context, c: Code, silent: Boolean = false) {
        copy(ctx, c.code, c.expiresAt, silent, c.id)
        val pcId = c.pcId ?: return
        if (c.test || c.used || !Prefs(ctx).configured) return
        synchronized(this) {
            selfReported += pcId
            if (selfReported.size > 50) selfReported.remove(selfReported.first())
        }
        val app = ctx.applicationContext
        thread(name = "mark-used") { runCatching { Api(app).markUsed(pcId) } }
    }

    /** Sequence number of the clip we set last; a scheduled clear only runs if it still matches. */
    private var lastClipSeq = 0L

    /** Id of the code we put on the clipboard last, or null. */
    private var lastClipId: String? = null

    /**
     * Puts [code] on the clipboard, marked as sensitive (keyboards and the clipboard preview then
     * hide it), and clears it again when the code expires.
     *
     * The clear runs only if this is still the newest clip we set. We cannot check whether the user
     * copied something else in the meantime: since Android 10 a background app cannot read the
     * clipboard. So in the rare case that the user copies their own text after our code and before
     * the code expires (or is used on another device), that text is cleared too. We accept this small
     * risk because a code left on the clipboard for hours is the bigger one. If the process dies
     * first, the clip is not cleared.
     */
    fun copy(ctx: Context, code: String, expiresAt: Long, silent: Boolean = false, id: String? = null) {
        val cm = ctx.getSystemService(ClipboardManager::class.java) ?: return
        val clip = ClipData.newPlainText("Code", code)
        clip.description.extras = PersistableBundle().apply { putBoolean(EXTRA_IS_SENSITIVE, true) }
        cm.setPrimaryClip(clip)
        if (!silent) android.widget.Toast.makeText(ctx, ctx.getString(R.string.copied, code), android.widget.Toast.LENGTH_SHORT).show()

        val seq = synchronized(this) {
            lastClipId = id
            ++lastClipSeq
        }
        val app = ctx.applicationContext
        main.postDelayed({
            if (synchronized(this) { lastClipSeq == seq }) {
                runCatching { app.getSystemService(ClipboardManager::class.java)?.clearPrimaryClip() }
            }
        }, (expiresAt - System.currentTimeMillis()).coerceAtLeast(0))
    }

    private fun clearClipIfFrom(ctx: Context, id: String) {
        val mine = synchronized(this) {
            val match = lastClipId == id
            if (match) {
                lastClipId = null
                lastClipSeq++ // the scheduled clear at expiry is no longer needed
            }
            match
        }
        if (mine) runCatching { ctx.getSystemService(ClipboardManager::class.java)?.clearPrimaryClip() }
    }

    private fun notifyListeners() {
        synchronized(this) { listeners.toList() }.forEach { it() }
    }

    /** ClipDescription.EXTRA_IS_SENSITIVE exists from API 33; older versions honour the same literal key. */
    private val EXTRA_IS_SENSITIVE =
        if (Build.VERSION.SDK_INT >= 33) ClipDescription.EXTRA_IS_SENSITIVE else "android.content.extra.IS_SENSITIVE"

    fun listen(l: () -> Unit) = synchronized(this) { listeners.add(l) }
    fun unlisten(l: () -> Unit) = synchronized(this) { listeners.remove(l) }
}
