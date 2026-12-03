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
        nm.createNotificationChannel(NotificationChannel(CH_CODES, ctx.getString(R.string.ch_codes_name), NotificationManager.IMPORTANCE_HIGH).apply {
            description = ctx.getString(R.string.ch_codes_desc)
            setShowBadge(false)
        })
        nm.createNotificationChannel(NotificationChannel(CH_SYNC, ctx.getString(R.string.ch_sync_name), NotificationManager.IMPORTANCE_MIN).apply {
            description = ctx.getString(R.string.ch_sync_desc)
            setShowBadge(false)
        })
    }

    fun syncNotification(ctx: Context, text: String): Notification {
        channels(ctx)
        val open = PendingIntent.getActivity(ctx, 0, Intent(ctx, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        return Notification.Builder(ctx, CH_SYNC)
            .setSmallIcon(R.drawable.ic_stat_code)
            .setContentTitle(ctx.getString(R.string.app_name))
            .setContentText(text)
            .setContentIntent(open)
            .setOngoing(true)
            .build()
    }

    fun updateSync(ctx: Context, text: String) {
        ctx.getSystemService(NotificationManager::class.java).notify(SYNC_ID, syncNotification(ctx, text))
    }

    /** Anmeldung bei Google/Microsoft abgelaufen oder widerrufen: einmal antippen, neu anmelden. */
    fun showReauth(ctx: Context, p: Provider) {
        channels(ctx)
        val open = PendingIntent.getActivity(
            ctx, 2000 + p.ordinal, Intent(ctx, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE,
        )
        val n = Notification.Builder(ctx, CH_CODES)
            .setSmallIcon(R.drawable.ic_stat_code)
            .setContentTitle(ctx.getString(R.string.reauth_title, p.label))
            .setContentText(ctx.getString(R.string.reauth_text))
            .setContentIntent(open)
            .setAutoCancel(true)
            .build()
        ctx.getSystemService(NotificationManager::class.java).notify(2000 + p.ordinal, n)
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
            .setSmallIcon(R.drawable.ic_stat_code)
            .setContentTitle("${c.code}  ·  ${c.service ?: "Code"}")
            .setContentText(c.label + if (Prefs(ctx).clipboard) ctx.getString(R.string.notif_in_clipboard) else "")
            .setCategory(Notification.CATEGORY_MESSAGE)
            .setTimeoutAfter(c.expiresAt - System.currentTimeMillis())
            .setAutoCancel(true)
            .addAction(Notification.Action.Builder(null, ctx.getString(R.string.notif_copy), copy).build())
            .build()
        ctx.getSystemService(NotificationManager::class.java).notify(nid, n)
    }
}
