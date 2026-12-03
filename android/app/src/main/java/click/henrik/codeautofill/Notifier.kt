package click.henrik.codeautofill

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent

object Notifier {
    const val CH_CODES = "codes"
    const val CH_SYNC = "sync"
    const val SYNC_ID = 1

    fun channels(ctx: Context) {
        val nm = ctx.getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(NotificationChannel(CH_CODES, "Neue Codes", NotificationManager.IMPORTANCE_HIGH).apply {
            description = "Zeigt neue Codes aus SMS, Gmail und Outlook"
            setShowBadge(false)
        })
        nm.createNotificationChannel(NotificationChannel(CH_SYNC, "Verbindung zum PC", NotificationManager.IMPORTANCE_MIN).apply {
            description = "Dauerhafte Benachrichtigung, solange die App auf Codes vom PC wartet"
            setShowBadge(false)
        })
    }

    fun syncNotification(ctx: Context, text: String): Notification {
        channels(ctx)
        val open = PendingIntent.getActivity(ctx, 0, Intent(ctx, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        return Notification.Builder(ctx, CH_SYNC)
            .setSmallIcon(android.R.drawable.ic_lock_idle_lock)
            .setContentTitle("Code Autofill")
            .setContentText(text)
            .setContentIntent(open)
            .setOngoing(true)
            .build()
    }

    fun updateSync(ctx: Context, text: String) {
        ctx.getSystemService(NotificationManager::class.java).notify(SYNC_ID, syncNotification(ctx, text))
    }

    fun showCode(ctx: Context, c: Code) {
        channels(ctx)
        val nid = 1000 + (c.id.hashCode() and 0xffff)
        val copy = PendingIntent.getBroadcast(
            ctx, nid,
            Intent(ctx, CopyReceiver::class.java).putExtra("code", c.code).putExtra("nid", nid),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val n = Notification.Builder(ctx, CH_CODES)
            .setSmallIcon(android.R.drawable.ic_lock_idle_lock)
            .setContentTitle("${c.code}  ·  ${c.service ?: "Code"}")
            .setContentText(c.label + if (Prefs(ctx).clipboard) " · in Zwischenablage" else "")
            .setCategory(Notification.CATEGORY_MESSAGE)
            .setTimeoutAfter(c.expiresAt - System.currentTimeMillis())
            .setAutoCancel(true)
            .addAction(Notification.Action.Builder(null, "Kopieren", copy).build())
            .build()
        ctx.getSystemService(NotificationManager::class.java).notify(nid, n)
    }
}
