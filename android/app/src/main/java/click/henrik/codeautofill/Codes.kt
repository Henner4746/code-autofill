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
import click.henrik.codeautofill.core.CodeBook
import click.henrik.codeautofill.core.UsedCode
import click.henrik.codeautofill.core.pcMarkUsed
import click.henrik.codeautofill.core.testCode
import kotlin.concurrent.thread

/** A received one-time code; built and decided in Rust (see [click.henrik.codeautofill.core.Code]). */
typealias Code = click.henrik.codeautofill.core.Code

/** How far the sender of a code can be trusted; only TRUSTED, non-finance codes are offered without a tap. */
typealias Trust = click.henrik.codeautofill.core.Trust

/** Why a code is shown with a warning instead of being offered right away. */
typealias Caution = click.henrik.codeautofill.core.Caution

/** Where the code came from: SMS, Gmail or Outlook. */
val Code.sourceName: String
    get() = when (source) {
        "sms" -> "SMS"
        "gmail" -> "Gmail"
        "outlook" -> "Outlook"
        "test" -> "Codehop"
        else -> source
    }

/** The service, or the sender's display name if the service is not known. */
val Code.displayName: String
    get() = service ?: from.substringBefore('<').trim().ifEmpty { "Code" }

val Code.label: String
    get() = "$displayName · $sourceName"

/** "just now" or "3 min ago". */
fun Code.ageText(ctx: Context, now: Long = System.currentTimeMillis()): String {
    val minutes = ((now - receivedAt) / 60_000).toInt()
    return if (minutes < 1) ctx.getString(R.string.age_now) else ctx.resources.getQuantityString(R.plurals.age_minutes, minutes, minutes)
}

/**
 * The app's codes. The list and its rules (twins, used state, expiry, what may be offered without a tap) live in
 * Rust ([CodeBook]); this object shows what it decides: notification, clipboard, and the screen's listeners.
 */
object CodeRepo {
    /** Created on first use, normally by the thread [CodehopApp] starts, which also loads the native library. */
    val book: CodeBook by lazy { CodeBook() }

    private val listeners = mutableSetOf<() -> Unit>()
    private val main = Handler(Looper.getMainLooper())

    fun recent(): List<Code> = book.recent(System.currentTimeMillis())

    fun get(id: String): Code? = book.get(id, System.currentTimeMillis())

    /** Codes for the keyboard strip and the Quick Settings tile: young, unused, trusted and not finance. */
    fun fresh(): List<Code> = book.fresh(System.currentTimeMillis())

    /** New code (from the SMS receiver): shown if the list takes it (not a twin, not expired, not used). */
    fun add(ctx: Context, c: Code) {
        if (book.add(c, System.currentTimeMillis())) added(ctx, c)
    }

    /**
     * A code the list took: notification, and for trusted, non-finance codes also the clipboard (Gboard then shows
     * it in the strip above the keyboard). Spam, unverified and bank/TAN codes are never copied without a tap.
     */
    fun added(ctx: Context, c: Code) {
        val app = ctx.applicationContext
        main.post {
            if (Prefs(app).clipboard && c.offeredDirectly) copy(app, c.code, c.expiresAt, silent = true, id = c.id)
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
        val nm = ctx.getSystemService(NotificationManager::class.java)
        book.removeTests().forEach { nm?.cancel(NotificationIds.forCode(it)) }
        add(ctx, testCode(ctx.getString(R.string.test_service), System.currentTimeMillis()))
    }

    /**
     * Another device (or this one, echoed back) used a code: grey it out, remove its notification, and clear the
     * clipboard if our last clip was this code and this phone did not report it itself.
     */
    fun usedElsewhere(ctx: Context, u: UsedCode) {
        val app = ctx.applicationContext
        main.post {
            app.getSystemService(NotificationManager::class.java)?.cancel(NotificationIds.forCode(u.code.id))
            if (!u.selfReported) clearClipIfFrom(app, u.code.id)
            notifyListeners()
        }
    }

    /**
     * The user copied [c] (app, notification or tile). If the paired PC knows the code, it is told that the code
     * was used, so Chrome on the PC greys it out too. Test codes are never reported.
     */
    fun copyByUser(ctx: Context, c: Code, silent: Boolean = false) {
        copy(ctx, c.code, c.expiresAt, silent, c.id)
        if (c.pcId == null) return
        val address = Prefs(ctx).address ?: return
        val pcId = book.reportCopy(c) ?: return
        thread(name = "mark-used") { runCatching { pcMarkUsed(address, pcId) } }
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
