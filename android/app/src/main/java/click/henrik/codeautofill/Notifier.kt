package click.henrik.codeautofill

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.LocaleList

object Notifier {
    const val CH_CODES = "codes"
    const val CH_SYNC = "sync"

    /** Silent channel (no sound, no heads-up) for spam, unverified and bank/TAN codes. */
    const val CH_CODES_QUIET = "codes_quiet"
    const val SYNC_ID = NotificationIds.SYNC

    /** Locales the channels were last created for; they are created again only when the language changes. */
    @Volatile private var channelsLocales: LocaleList? = null

    /**
     * Creates the channels, or renames them after a language change. Each call is three binder calls, so it runs
     * once per process and language instead of before every notification.
     */
    fun channels(ctx: Context) {
        val locales = ctx.resources.configuration.locales
        if (locales == channelsLocales) return
        createChannels(ctx)
        channelsLocales = locales
    }

    private fun createChannels(ctx: Context) {
        val nm = ctx.getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(NotificationChannel(CH_CODES, ctx.getString(R.string.ch_codes_name), NotificationManager.IMPORTANCE_HIGH).apply {
            description = ctx.getString(R.string.ch_codes_desc)
            setShowBadge(false)
        })
        nm.createNotificationChannel(NotificationChannel(CH_CODES_QUIET, ctx.getString(R.string.ch_codes_quiet_name), NotificationManager.IMPORTANCE_LOW).apply {
            description = ctx.getString(R.string.ch_codes_quiet_desc)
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
            // No timestamp: the status only changes when its text does, so the notification is not re-posted every round
            .setShowWhen(false)
            .build()
    }

    fun updateSync(ctx: Context, text: String) {
        ctx.getSystemService(NotificationManager::class.java).notify(SYNC_ID, syncNotification(ctx, text))
    }

    /**
     * The sign-in at Google/Microsoft expired or was revoked: one tap opens the app to sign in again.
     * Posted once per expiry (see [AuthPersist.markNeedsReauth]); cancelled by a new sign-in or sign-out.
     */
    fun showReauth(ctx: Context, p: Provider) {
        channels(ctx)
        val open = PendingIntent.getActivity(
            ctx, NotificationIds.REAUTH_BASE + p.ordinal, Intent(ctx, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE,
        )
        val n = Notification.Builder(ctx, CH_CODES)
            .setSmallIcon(R.drawable.ic_stat_code)
            .setContentTitle(ctx.getString(R.string.reauth_title, p.label))
            .setContentText(ctx.getString(R.string.reauth_text))
            .setContentIntent(open)
            .setAutoCancel(true)
            .build()
        ctx.getSystemService(NotificationManager::class.java).notify(NotificationIds.REAUTH_BASE + p.ordinal, n)
    }

    fun cancelReauth(ctx: Context, p: Provider) {
        ctx.getSystemService(NotificationManager::class.java).cancel(NotificationIds.REAUTH_BASE + p.ordinal)
    }

    fun showCode(ctx: Context, c: Code) {
        channels(ctx)
        val nid = NotificationIds.forCode(c.id)
        val copy = PendingIntent.getBroadcast(
            ctx, nid,
            Intent(ctx, CopyReceiver::class.java)
                .putExtra("id", c.id)
                .putExtra("code", c.code)
                .putExtra("expiresAt", c.expiresAt)
                .putExtra("nid", nid),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val timeout = c.expiresAt - System.currentTimeMillis()
        // Lock screen: only "Code from <service>", never the digits or the sender's number.
        val publicVersion = Notification.Builder(ctx, if (Policy.headsUp(c)) CH_CODES else CH_CODES_QUIET)
            .setSmallIcon(R.drawable.ic_stat_code)
            .setContentTitle(ctx.getString(R.string.notif_public_title, Format.publicName(c.service, c.source)))
            .setCategory(Notification.CATEGORY_MESSAGE)
            .build()
        // Spam, unverified and bank/TAN codes: silent channel, a warning in front, never on the clipboard by itself
        val caution = cautionText(ctx, Policy.caution(c))
        val onClipboard = Prefs(ctx).clipboard && Policy.autoCopy(c)
        val n = Notification.Builder(ctx, if (Policy.headsUp(c)) CH_CODES else CH_CODES_QUIET)
            .setSmallIcon(R.drawable.ic_stat_code)
            .setContentTitle("${Format.groupCode(c.code)}  ·  ${c.service ?: "Code"}")
            .setContentText(
                listOfNotNull(caution, c.label).joinToString(" · ") +
                    if (onClipboard) ctx.getString(R.string.notif_in_clipboard) else "",
            )
            .setCategory(Notification.CATEGORY_MESSAGE)
            .setVisibility(Notification.VISIBILITY_PRIVATE)
            .setPublicVersion(publicVersion)
            .setTimeoutAfter(timeout)
            .setAutoCancel(true)
            // Tapping the body copies the code, same as the action button.
            .setContentIntent(copy)
            .addAction(
                Notification.Action.Builder(null, ctx.getString(R.string.notif_copy, Format.groupCode(c.code)), copy).build(),
            )
            .build()
        ctx.getSystemService(NotificationManager::class.java).notify(nid, n)
    }

    /** Short warning shown with a code ("Spam", "Unverified sender", "Bank or payment code"), or null. */
    fun cautionText(ctx: Context, caution: Caution?): String? = when (caution) {
        Caution.SPAM -> ctx.getString(R.string.caution_spam)
        Caution.UNVERIFIED -> ctx.getString(R.string.caution_unverified)
        Caution.FINANCE -> ctx.getString(R.string.caution_finance)
        null -> null
    }
}
