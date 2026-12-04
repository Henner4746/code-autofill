package click.henrik.codeautofill

import android.app.NotificationManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.SystemClock
import android.provider.Telephony
import java.net.SocketTimeoutException
import java.util.UUID
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit

/**
 * Incoming SMS: the code is found on the phone and offered right away (notification, clipboard,
 * keyboard strip). Only afterwards, and only if a code was found, the SMS is forwarded once to the
 * paired PC so Chrome there gets it too. An SMS without a code never leaves the phone.
 *
 * Nothing runs on the main thread: the SMS is read, parsed and checked on one background thread (goAsync), so
 * SMS are handled one after the other in the order they arrived, and all of it ends within [SmsBudget.TOTAL_MS].
 */
class SmsReceiver : BroadcastReceiver() {
    override fun onReceive(ctx: Context, intent: Intent) {
        if (intent.action != Telephony.Sms.Intents.SMS_RECEIVED_ACTION) return
        val deadline = SystemClock.elapsedRealtime() + SmsBudget.TOTAL_MS
        val app = ctx.applicationContext
        val pending = goAsync()
        worker.execute {
            try {
                handle(app, intent, deadline)
            } finally {
                pending.finish()
            }
        }
    }

    private fun handle(ctx: Context, intent: Intent, deadline: Long) {
        val parts = Telephony.Sms.Intents.getMessagesFromIntent(intent) ?: return
        // Reassemble multipart SMS per sender
        val bySender = parts.groupBy { it.displayOriginatingAddress ?: it.originatingAddress ?: "" }
        val toForward = mutableListOf<Triple<String, String, Long>>()
        for ((from, msgs) in bySender) {
            val text = msgs.joinToString("") { it.displayMessageBody ?: it.messageBody ?: "" }
            val ts = msgs.first().timestampMillis.takeIf { it > 0 } ?: System.currentTimeMillis()
            val found = Extract.find(text) ?: continue
            // Bank, payment and TAN codes are shown but never copied or suggested without a tap.
            // The service list is parsed here on the first SMS of the process, then kept (Services.load).
            val v = Policy.classifySms(Services.load(ctx), from, text, found.originDomain)
            CodeRepo.add(
                ctx,
                Code(
                    UUID.randomUUID().toString(), found.code, "sms", v.service?.name, from, ts, ts + CODE_TTL_MS,
                    trust = v.trust, finance = v.finance,
                ),
            )
            toForward += Triple(from, text, ts)
        }
        if (toForward.isEmpty() || !Prefs(ctx).configured) return
        for ((from, text, ts) in toForward) forward(ctx, from, text, ts, deadline)
    }

    /**
     * Single attempt with short timeouts (3 s connect, 5 s read, less when the receiver's time runs out): the
     * code is already on the phone.
     */
    private fun forward(ctx: Context, from: String, text: String, ts: Long, deadline: Long) {
        try {
            val (connect, read) = SmsBudget.forwardTimeouts(deadline - SystemClock.elapsedRealtime())
                ?: throw SocketTimeoutException("timeout")
            Api(ctx).postSms(from, text, ts, connectTimeoutMs = connect, readTimeoutMs = read)
        } catch (e: Exception) {
            PcLink.failed(ctx, ctx.getString(R.string.err_sms_forward, e.message ?: e.javaClass.simpleName))
        }
    }

    private companion object {
        const val CODE_TTL_MS = 10 * 60_000L

        /** One thread for all SMS, in arrival order; it ends when idle, so no thread is kept for a rare event. */
        val worker = ThreadPoolExecutor(0, 1, 10, TimeUnit.SECONDS, LinkedBlockingQueue())
    }
}

class BootReceiver : BroadcastReceiver() {
    override fun onReceive(ctx: Context, intent: Intent) {
        if (intent.action != Intent.ACTION_BOOT_COMPLETED && intent.action != Intent.ACTION_MY_PACKAGE_REPLACED) return
        if (SyncService.shouldRun(ctx)) SyncService.start(ctx)
    }
}

/** "Copy" in a code notification (button or body). */
class CopyReceiver : BroadcastReceiver() {
    override fun onReceive(ctx: Context, intent: Intent) {
        val known = intent.getStringExtra("id")?.let { CodeRepo.get(it) }
        if (known != null) {
            // Also tells the paired PC that the code was used, if it knows the code
            CodeRepo.copyByUser(ctx, known)
        } else {
            // The process was restarted since the notification was posted: the code is only in the intent
            val code = intent.getStringExtra("code") ?: return
            val expiresAt = intent.getLongExtra("expiresAt", System.currentTimeMillis() + 10 * 60_000L)
            CodeRepo.copy(ctx, code, expiresAt)
        }
        ctx.getSystemService(NotificationManager::class.java).cancel(intent.getIntExtra("nid", 0))
    }
}
