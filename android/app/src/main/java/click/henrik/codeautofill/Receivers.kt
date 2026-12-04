package click.henrik.codeautofill

import android.app.NotificationManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.provider.Telephony
import java.util.UUID
import kotlin.concurrent.thread

/**
 * Incoming SMS: the code is found on the phone and offered right away (notification, clipboard,
 * keyboard strip). Only afterwards, and only if a code was found, the SMS is forwarded once to the
 * paired PC so Chrome there gets it too. An SMS without a code never leaves the phone.
 */
class SmsReceiver : BroadcastReceiver() {
    override fun onReceive(ctx: Context, intent: Intent) {
        if (intent.action != Telephony.Sms.Intents.SMS_RECEIVED_ACTION) return
        val parts = Telephony.Sms.Intents.getMessagesFromIntent(intent) ?: return
        // Reassemble multipart SMS per sender
        val bySender = parts.groupBy { it.displayOriginatingAddress ?: it.originatingAddress ?: "" }
        val toForward = mutableListOf<Triple<String, String, Long>>()
        for ((from, msgs) in bySender) {
            val text = msgs.joinToString("") { it.displayMessageBody ?: it.messageBody ?: "" }
            val ts = msgs.first().timestampMillis.takeIf { it > 0 } ?: System.currentTimeMillis()
            val found = Extract.find(text) ?: continue
            // Bank, payment and TAN codes are shown but never copied or suggested without a tap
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
        val pending = goAsync()
        thread(name = "sms-forward") {
            try {
                for ((from, text, ts) in toForward) forward(ctx, from, text, ts)
            } finally {
                pending.finish()
            }
        }
    }

    /** Single attempt with short timeouts (3 s connect, 5 s read): the code is already on the phone. */
    private fun forward(ctx: Context, from: String, text: String, ts: Long) {
        try {
            Api(ctx).postSms(from, text, ts, connectTimeoutMs = 3_000, readTimeoutMs = 5_000)
        } catch (e: Exception) {
            Prefs(ctx).lastError = ctx.getString(R.string.err_sms_forward, e.message ?: e.javaClass.simpleName)
        }
    }

    private companion object {
        const val CODE_TTL_MS = 10 * 60_000L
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
