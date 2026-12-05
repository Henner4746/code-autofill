package click.henrik.codeautofill

import android.app.NotificationManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.SystemClock
import android.provider.Telephony
import click.henrik.codeautofill.core.PcAddress
import click.henrik.codeautofill.core.PcException
import click.henrik.codeautofill.core.pcForwardSms
import click.henrik.codeautofill.core.smsBudgetMs
import click.henrik.codeautofill.core.smsCode
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/**
 * Incoming SMS: the code is found on the phone and offered right away (notification, clipboard,
 * keyboard strip). Only afterwards, and only if a code was found, the SMS is forwarded once to the
 * paired PC so Chrome there gets it too. An SMS without a code never leaves the phone.
 *
 * Nothing runs on the main thread: the SMS is read, handed to the native library (which finds and classifies the
 * code) and forwarded on one background thread (goAsync), so SMS are handled one after the other in the order they
 * arrived, and all of it ends within the receiver's budget ([smsBudgetMs]).
 */
class SmsReceiver : BroadcastReceiver() {
    override fun onReceive(ctx: Context, intent: Intent) {
        if (intent.action != Telephony.Sms.Intents.SMS_RECEIVED_ACTION) return
        val arrived = SystemClock.elapsedRealtime()
        val app = ctx.applicationContext
        val pending = goAsync()
        worker.execute {
            try {
                handle(app, intent, arrived + smsBudgetMs())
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
            // Bank, payment and TAN codes are shown but never copied or suggested without a tap
            val code = smsCode(from, text, ts, System.currentTimeMillis()) ?: continue
            CodeRepo.add(ctx, code)
            toForward += Triple(from, text, ts)
        }
        if (toForward.isEmpty()) return
        val address = Prefs(ctx).address ?: return
        for ((from, text, ts) in toForward) forward(ctx, address, from, text, ts, deadline)
    }

    /** Single attempt with short timeouts, less when the receiver's time runs out: the code is already on the phone. */
    private fun forward(ctx: Context, address: PcAddress, from: String, text: String, ts: Long, deadline: Long) {
        try {
            pcForwardSms(address, from, text, ts, deadline - SystemClock.elapsedRealtime())
        } catch (e: Exception) {
            val reason = if (e is PcException) pcErrorText(ctx, e) else e.message ?: e.javaClass.simpleName
            PcLink.failed(ctx, ctx.getString(R.string.err_sms_forward, reason))
        }
    }

    private companion object {
        /** One thread for all SMS, in arrival order; it ends when idle, so no thread is kept for a rare event. */
        val worker = ThreadPoolExecutor(0, 1, 10, TimeUnit.SECONDS, LinkedBlockingQueue())
    }
}

class BootReceiver : BroadcastReceiver() {
    override fun onReceive(ctx: Context, intent: Intent) {
        if (intent.action != Intent.ACTION_BOOT_COMPLETED && intent.action != Intent.ACTION_MY_PACKAGE_REPLACED) return
        if (SyncService.shouldRun(ctx)) SyncService.start(ctx)
        if (intent.action == Intent.ACTION_MY_PACKAGE_REPLACED) {
            // The downloaded update is installed now: delete it, and check again in about an hour
            val app = ctx.applicationContext
            val pending = goAsync()
            thread(name = "update-replaced") {
                try {
                    Updates.packageReplaced(app)
                } finally {
                    pending.finish()
                }
            }
        }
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
