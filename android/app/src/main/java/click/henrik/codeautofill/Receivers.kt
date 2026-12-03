package click.henrik.codeautofill

import android.app.NotificationManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.provider.Telephony
import java.util.UUID
import kotlin.concurrent.thread

/** Eingehende SMS: an den PC weiterleiten; ist der PC nicht erreichbar, Code direkt auf dem Handy anbieten. */
class SmsReceiver : BroadcastReceiver() {
    override fun onReceive(ctx: Context, intent: Intent) {
        if (intent.action != Telephony.Sms.Intents.SMS_RECEIVED_ACTION) return
        val parts = Telephony.Sms.Intents.getMessagesFromIntent(intent) ?: return
        // Mehrteilige SMS nach Absender zusammensetzen
        val bySender = parts.groupBy { it.displayOriginatingAddress ?: it.originatingAddress ?: "" }
        val pending = goAsync()
        thread(name = "sms-forward") {
            try {
                for ((from, msgs) in bySender) {
                    val text = msgs.joinToString("") { it.displayMessageBody ?: it.messageBody ?: "" }
                    val ts = msgs.first().timestampMillis.takeIf { it > 0 } ?: System.currentTimeMillis()
                    handle(ctx, from, text, ts)
                }
            } finally {
                pending.finish()
            }
        }
    }

    private fun handle(ctx: Context, from: String, text: String, ts: Long) {
        val prefs = Prefs(ctx)
        if (prefs.configured) {
            repeat(3) { attempt ->
                try {
                    Api(ctx).postSms(from, text, ts)?.let { CodeRepo.add(ctx, it) }
                    return
                } catch (e: Exception) {
                    prefs.lastError = ctx.getString(R.string.err_sms_forward, e.message ?: "")
                    Thread.sleep(1500L * (attempt + 1))
                }
            }
        }
        // Fallback: lokal erkennen, damit der Code trotzdem in der Tastaturleiste landet
        LocalExtract.extract(text)?.let { code ->
            CodeRepo.add(ctx, Code(UUID.randomUUID().toString(), code, "sms", null, from, ts, ts + 10 * 60_000))
        }
    }
}

class BootReceiver : BroadcastReceiver() {
    override fun onReceive(ctx: Context, intent: Intent) {
        if (intent.action != Intent.ACTION_BOOT_COMPLETED && intent.action != Intent.ACTION_MY_PACKAGE_REPLACED) return
        if (SyncService.shouldRun(ctx)) SyncService.start(ctx)
    }
}

class CopyReceiver : BroadcastReceiver() {
    override fun onReceive(ctx: Context, intent: Intent) {
        val code = intent.getStringExtra("code") ?: return
        CodeRepo.copy(ctx, code)
        ctx.getSystemService(NotificationManager::class.java).cancel(intent.getIntExtra("nid", 0))
    }
}
