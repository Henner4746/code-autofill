package click.henrik.codeautofill

import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.Network
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import click.henrik.codeautofill.core.Engine
import click.henrik.codeautofill.core.EngineHost
import click.henrik.codeautofill.core.MailProvider
import click.henrik.codeautofill.core.MailStatus
import click.henrik.codeautofill.core.PcException
import click.henrik.codeautofill.core.PcStatus
import click.henrik.codeautofill.core.TokenException
import click.henrik.codeautofill.core.UsedCode
import click.henrik.codeautofill.core.wakePc
import click.henrik.codeautofill.core.burst as nativeBurst
import click.henrik.codeautofill.core.mailFailing as nativeMailFailing
import click.henrik.codeautofill.core.wake as nativeWake
import net.openid.appauth.AuthorizationService
import java.util.concurrent.CopyOnWriteArraySet
import kotlin.concurrent.thread

/**
 * Fetches codes in the background:
 *  - directly from Gmail / Outlook (after signing in in the app), mostly in bursts: every 3 s for 2 minutes once an
 *    OTP field asks for autofill or the app is opened, otherwise every 20 s while the screen is on;
 *  - optionally from the user's own PC (long polling) if the app is paired with the companion; the same poll brings
 *    `used` events, so a code entered on the PC is greyed out here and its notification removed.
 * No third-party server: mail is read directly from Google/Microsoft and only evaluated on the device.
 *
 * Both loops, the mail and PC clients and every decision they make run in the native library ([Engine]); this
 * service gives them their threads, the foreground notification, the network and screen state, access tokens
 * (AppAuth and the Keystore stay here), the settings, and shows what they find. Stops itself when no account is
 * usable and no PC is paired.
 */
class SyncService : Service() {
    @Volatile private var running = false
    @Volatile private var mailStatus = ""
    @Volatile private var pcStatus = ""
    @Volatile private var shown = ""
    @Volatile private var lastStartId = 0

    private lateinit var engine: Engine

    /** One AuthorizationService for the whole lifetime of the service, disposed in [onDestroy]. */
    private lateinit var auth: AuthorizationService

    /** Screen on: idle polling resumes at once, so the mail loop can sleep through the time the screen is off. */
    private val screenOn = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) = wake()
    }

    /**
     * The default network as the callback last reported it, and whether this app is blocked from using it; the
     * engine is told after every change, so its loops ask nothing before a poll.
     */
    @Volatile private var defaultNetwork: Network? = null
    @Volatile private var networkBlocked = false
    /** Guards the start-up read of the network against callbacks that already reported (see [onCreate]). */
    private val networkLock = Any()
    private var networkReported = false

    private fun pushOnline() = engine.setOnline(defaultNetwork != null && !networkBlocked)

    /**
     * Keeps [defaultNetwork] and [networkBlocked] current. When the network comes back (or the app may use it again)
     * the PC loop, waiting while offline, connects at once.
     */
    private val network = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(network: Network) {
            // Always followed right away by onBlockedStatusChanged, which wakes the PC loop once the blocked state of
            // this network is known (waking it here could let it try a network it may not use)
            synchronized(networkLock) {
                networkReported = true
                defaultNetwork = network
                pushOnline()
            }
        }

        override fun onLost(network: Network) {
            // A switch to another network reports that one in onAvailable; only the current one going away counts
            synchronized(networkLock) {
                networkReported = true
                if (defaultNetwork == network) defaultNetwork = null
                pushOnline()
            }
        }

        override fun onBlockedStatusChanged(network: Network, blocked: Boolean) {
            networkBlocked = blocked
            pushOnline()
            if (!blocked) wakePc()
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        auth = AuthorizationService(applicationContext)
        engine = Engine(Host(), CodeRepo.book)
        // A protected system broadcast: no export flag needed
        registerReceiver(screenOn, IntentFilter(Intent.ACTION_SCREEN_ON))
        val cm = getSystemService(ConnectivityManager::class.java)
        // Registered first, then read once (null also when the network is blocked for this app): read the other way
        // round, a network lost in between would stay "current" with no callback left to correct it. A callback that
        // already reported wins over the read.
        cm.registerDefaultNetworkCallback(network)
        val current = cm.activeNetwork
        synchronized(networkLock) {
            if (!networkReported) defaultNetwork = current
            pushOnline()
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        lastStartId = startId
        // Paired or saved in the app: the PC loop stops waiting for a pairing
        wakePc()
        val n = Notifier.syncNotification(this, shown.ifEmpty { getString(R.string.sync_connecting) })
        if (Build.VERSION.SDK_INT >= 34) {
            startForeground(Notifier.SYNC_ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
        } else {
            startForeground(Notifier.SYNC_ID, n)
        }
        if (!running) {
            running = true
            val e = engine
            thread(name = "mail-sync") { e.runMailLoop() }
            thread(name = "pc-sync") { e.runPcLoop() }
        }
        return START_STICKY
    }

    /** What the engine asks of the app; called on the two loop threads. */
    private inner class Host : EngineHost {
        private val prefs = Prefs(this@SyncService)
        private val pm = getSystemService(PowerManager::class.java)
        private val ctx get() = this@SyncService

        override fun shouldRun() = shouldRun(ctx)

        // stopSelf(startId) keeps the service if a newer start came in meanwhile
        override fun stopSelf() = stopSelfResult(lastStartId)

        override fun activeAccounts() = Provider.entries.filter { Accounts.isActive(ctx, it) }.map { it.core }

        override fun generation(provider: MailProvider) = Accounts.generation(ctx, Provider.of(provider))

        override fun accessToken(provider: MailProvider, forceRefresh: Boolean): String = try {
            Accounts.accessToken(ctx, Provider.of(provider), auth, forceRefresh)
        } catch (e: Accounts.ReauthRequired) {
            throw TokenException.Reauth(e.generation)
        } catch (e: Exception) {
            throw TokenException.Failed(e.message ?: e.javaClass.simpleName)
        }

        override fun reauthRequired(provider: MailProvider, generation: Long) {
            // Polling for this account stops; the notification is posted only when the flag is newly set
            val p = Provider.of(provider)
            if (Accounts.persist(ctx).markNeedsReauth(p.id, generation)) {
                Notifier.showReauth(ctx, p)
                StatusEvents.changed()
            }
        }

        override fun statusChanged() = StatusEvents.changed()

        override fun screenOn() = pm.isInteractive

        override fun mailCursor(provider: MailProvider) = prefs.mailCursor(Provider.of(provider))

        override fun setMailCursor(provider: MailProvider, value: Long) = prefs.setMailCursor(Provider.of(provider), value)

        override fun gmailHistoryId() = prefs.gmailHistoryId

        override fun setGmailHistoryId(value: String) {
            prefs.gmailHistoryId = value
        }

        override fun pcAddress() = prefs.address

        // In memory after every long poll; the settings only when the link came back or every few minutes
        override fun pcSynced(now: Long) = PcLink.synced(ctx, now)

        override fun pcFailed(error: PcException) = PcLink.failed(ctx, pcErrorText(ctx, error))

        override fun codeAdded(code: Code) = CodeRepo.added(ctx, code)

        // Used on another device (or echoed back after this phone reported it): grey out, drop the notification
        override fun codeUsed(used: UsedCode) = CodeRepo.usedElsewhere(ctx, used)

        override fun mailStatus(status: MailStatus) = setMail(
            when (status) {
                is MailStatus.Idle -> ""
                is MailStatus.Failed -> getString(R.string.sync_mail_error)
                is MailStatus.Ready -> getString(R.string.sync_mail_ready, status.providers.joinToString(", ") { Provider.of(it).label })
            },
        )

        override fun pcStatus(status: PcStatus) = setPc(
            when (status) {
                PcStatus.NOT_PAIRED -> ""
                PcStatus.OFFLINE -> getString(R.string.sync_offline)
                PcStatus.CONNECTED -> getString(R.string.sync_connected)
                PcStatus.UNREACHABLE -> getString(R.string.sync_unreachable)
            },
        )
    }

    // ------------------------------------------------------------------ Status

    private fun setMail(s: String) {
        mailStatus = s
        render()
    }

    private fun setPc(s: String) {
        pcStatus = s
        render()
    }

    /** Re-posts the ongoing notification only when its text changed. */
    @Synchronized
    private fun render() {
        val text = listOf(mailStatus, pcStatus.takeIf { it.isNotEmpty() }?.let { getString(R.string.sync_pc_prefix, it) })
            .filter { !it.isNullOrEmpty() }
            .joinToString(" · ")
            .ifEmpty { getString(R.string.sync_idle) }
        if (text != shown && running) {
            shown = text
            Notifier.updateSync(this, text)
        }
    }

    override fun onDestroy() {
        running = false
        // Waits end at once; a request in flight is finished first, then the loops return
        engine.stop()
        unregisterReceiver(screenOn)
        runCatching { getSystemService(ConnectivityManager::class.java).unregisterNetworkCallback(network) }
        auth.dispose()
        // Freed once both loops have returned
        engine.close()
        super.onDestroy()
    }

    companion object {
        fun mailFailing(p: Provider): Boolean = nativeMailFailing(p.core)

        fun start(ctx: Context) {
            ctx.startForegroundService(Intent(ctx, SyncService::class.java))
        }

        /**
         * A code is about to be needed (an OTP field asks for autofill, the app was opened or its notification
         * tapped): poll mail every 3 s for the next 2 minutes.
         */
        fun burst(ctx: Context) {
            nativeBurst(System.currentTimeMillis())
            if (shouldRun(ctx)) runCatching { start(ctx) }
        }

        /** Lets both loops decide again right away, e.g. after a sign-in, a sign-out or a change of the PC settings. */
        fun wake() = nativeWake()

        fun shouldRun(ctx: Context) = Accounts.anyActive(ctx) || Prefs(ctx).configured
    }
}

/**
 * Tells the main screen that background state it shows has changed: the PC link came back or failed, a mail account
 * started or stopped failing, or a sign-in expired. Listeners run on the thread that made the change. New and used
 * codes have their own listeners ([CodeRepo.listen]).
 */
object StatusEvents {
    private val listeners = CopyOnWriteArraySet<() -> Unit>()

    fun listen(l: () -> Unit) {
        listeners += l
    }

    fun unlisten(l: () -> Unit) {
        listeners -= l
    }

    fun changed() = listeners.forEach { it() }
}
