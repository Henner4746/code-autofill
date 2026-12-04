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
import net.openid.appauth.AuthorizationService
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CopyOnWriteArraySet
import java.util.concurrent.Semaphore
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/**
 * Fetches codes in the background:
 *  - directly from Gmail / Outlook (after signing in in the app), mostly in bursts: every 3 s for 2 minutes once an
 *    OTP field asks for autofill or the app is opened, otherwise every 20 s while the screen is on (see [PollSchedule]);
 *  - optionally from the user's own PC (long polling) if the app is paired with the companion; the same poll brings
 *    `used` events, so a code entered on the PC is greyed out here and its notification removed.
 * No third-party server: mail is read directly from Google/Microsoft and only evaluated on the device.
 * Stops itself when no account is usable and no PC is paired.
 */
class SyncService : Service() {
    @Volatile private var running = false
    @Volatile private var mailStatus = ""
    @Volatile private var pcStatus = ""
    @Volatile private var shown = ""
    @Volatile private var lastStartId = 0
    private val workers = mutableListOf<Thread>()

    // Mail thread only
    private val seen = LinkedHashSet<String>()
    private val rateLimitedUntil = HashMap<Provider, Long>()

    /**
     * Where reading each account's mail stopped, current in memory; the settings get it only every few minutes
     * or after new mail was read (see [PersistPolicy]). [written] is the value in the settings, so a reset there
     * (sign-out, new sign-in) is noticed.
     */
    /** [lastMailAt]: the last poll that read new mail, see [PersistPolicy.mailCursorDue]. */
    private class MailCursor(val generation: Long, var value: Long, var written: Long, var lastMailAt: Long = 0)
    private val cursors = HashMap<Provider, MailCursor>()

    /** One AuthorizationService for the whole lifetime of the service, disposed in [onDestroy]. */
    private lateinit var auth: AuthorizationService

    /** Screen on: idle polling resumes at once, so the mail loop can sleep through the time the screen is off. */
    private val screenOn = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) = wake()
    }

    /**
     * The default network as the callback last reported it, and whether this app is blocked from using it: both
     * loops ask [online] before every poll, which then costs no binder call.
     */
    @Volatile private var defaultNetwork: Network? = null
    @Volatile private var networkBlocked = false
    /** Guards the start-up read of the network against callbacks that already reported (see [onCreate]). */
    private val networkLock = Any()
    private var networkReported = false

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
            }
        }

        override fun onLost(network: Network) {
            // A switch to another network reports that one in onAvailable; only the current one going away counts
            synchronized(networkLock) {
                networkReported = true
                if (defaultNetwork == network) defaultNetwork = null
            }
        }

        override fun onBlockedStatusChanged(network: Network, blocked: Boolean) {
            networkBlocked = blocked
            if (!blocked) pcWakeups.release()
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        auth = AuthorizationService(applicationContext)
        // A protected system broadcast: no export flag needed
        registerReceiver(screenOn, IntentFilter(Intent.ACTION_SCREEN_ON))
        val cm = getSystemService(ConnectivityManager::class.java)
        // Registered first, then read once (null also when the network is blocked for this app): read the other way
        // round, a network lost in between would stay "current" with no callback left to correct it. A callback that
        // already reported wins over the read.
        cm.registerDefaultNetworkCallback(network)
        val current = cm.activeNetwork
        synchronized(networkLock) { if (!networkReported) defaultNetwork = current }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        lastStartId = startId
        // Paired or saved in the app: the PC loop stops waiting for a pairing
        pcWakeups.release()
        val n = Notifier.syncNotification(this, shown.ifEmpty { getString(R.string.sync_connecting) })
        if (Build.VERSION.SDK_INT >= 34) {
            startForeground(Notifier.SYNC_ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
        } else {
            startForeground(Notifier.SYNC_ID, n)
        }
        if (!running) {
            running = true
            workers += thread(name = "mail-sync") { mailLoop() }
            workers += thread(name = "pc-sync") { pcLoop() }
        }
        return START_STICKY
    }

    // ------------------------------------------------------------------ Mail (Gmail / Outlook)

    private fun mailLoop() {
        val prefs = Prefs(this)
        val pm = getSystemService(PowerManager::class.java)
        var lastPoll = 0L
        while (running) {
            if (!shouldRun(this)) {
                // Nothing signed in (or every sign-in expired) and no PC paired: nothing to do in the background.
                // stopSelf(startId) keeps the service if a newer start came in meanwhile.
                if (stopSelfResult(lastStartId)) return
                pause(PollSchedule.RECHECK_MS)
                continue
            }
            val accounts = Provider.entries.filter { Accounts.isActive(this, it) }
            if (accounts.isEmpty()) {
                setMail("")
                // Nothing to poll until a sign-in, which wakes the loop (see [wake])
                pause(IDLE_WAIT_MS)
                continue
            }
            val now = System.currentTimeMillis()
            val until = burstUntil
            val interactive = pm.isInteractive
            val plan = PollSchedule.plan(now, lastPoll, until, interactive)
            if (!plan.pollNow) {
                // Screen off and no burst: nothing is due until the screen turns on or a burst starts, and both
                // wake the loop, so it does not need to look again every few seconds
                pause(if (PollSchedule.interval(now, until, interactive) == null) IDLE_WAIT_MS else plan.waitMs)
                continue
            }
            lastPoll = now
            if (!online()) continue
            val ok = mutableListOf<String>()
            for (p in accounts) {
                if (now < (rateLimitedUntil[p] ?: 0L)) continue
                try {
                    pollProvider(p, prefs)
                    ok += p.label
                    setFailing(p, false)
                } catch (e: Accounts.ReauthRequired) {
                    // Polling for this account stops; the notification is posted only when the flag is newly set
                    setFailing(p, false)
                    if (Accounts.persist(this).markNeedsReauth(p.id, e.generation)) {
                        Notifier.showReauth(this, p)
                        StatusEvents.changed()
                    }
                } catch (e: HttpError) {
                    setFailing(p, true)
                    if (e.status == 429) rateLimitedUntil[p] = now + RATE_LIMIT_PAUSE_MS
                } catch (e: Exception) {
                    // Network error: try again on the next round
                    setFailing(p, true)
                }
            }
            // A burst keeps running after a code was found: a resend or the next login step often brings another one
            setMail(if (ok.isEmpty()) getString(R.string.sync_mail_error) else getString(R.string.sync_mail_ready, ok.joinToString(", ")))
        }
    }

    private fun pollProvider(p: Provider, prefs: Prefs) {
        val generation = Accounts.generation(this, p)
        val now = System.currentTimeMillis()
        val stored = prefs.mailCursor(p)
        val mem = cursors[p]?.takeIf { it.generation == generation && it.written == stored }
            ?: MailCursor(generation, stored, stored).also { cursors[p] = it }
        val cursor = mem.value
        val since = maxOf(cursor, now - CODE_TTL_MS) - PersistPolicy.MAIL_OVERLAP_MS
        var historyId: String? = null
        val messages = withFreshToken(p, generation) { token ->
            when (p) {
                Provider.GOOGLE -> {
                    val (ids, h) = gmailNewIds(token, prefs, cursor, since, now)
                    historyId = h
                    ids.filter { !seen.contains("${p.id}:$it") }.map { GmailClient.message(token, it) }
                }
                Provider.MICROSOFT -> GraphClient.newMessages(token, since).filter { !seen.contains("${p.id}:${it.id}") }
            }
        }
        // Signed out (or signed in again) while this poll ran: drop its results instead of bringing anything back
        if (Accounts.generation(this, p) != generation) return
        val services = Services.load(this)
        for (m in messages) {
            remember("${p.id}:${m.id}")
            if (now - m.receivedAt > CODE_TTL_MS) continue
            val text = m.subject + "\n" + m.text
            val r = Extract.find(text) ?: continue
            val source = if (p == Provider.GOOGLE) "gmail" else "outlook"
            // Same sender check as the companion: spam folder, DMARC/DKIM of the topmost Authentication-Results header
            val v = Policy.classifyMail(services, source, m.from, text, m.authResults, m.spam, r.originDomain)
            // The service name is shown only for a verified sender; otherwise the display name the sender chose
            val name = v.service?.name?.takeIf { v.trust == Trust.TRUSTED } ?: m.fromName.ifEmpty { null }
            CodeRepo.add(
                this,
                Code(
                    "$source-${m.id}", r.code, source, name, m.from, m.receivedAt, m.receivedAt + CODE_TTL_MS,
                    trust = v.trust, finance = v.finance,
                ),
            )
        }
        if (Accounts.generation(this, p) != generation) return
        mem.value = now
        if (messages.isNotEmpty()) mem.lastMailAt = now
        // New mail was read: written at once and again once the search overlap has passed, so a restarted service
        // does not read that mail and offer its codes a second time
        if (PersistPolicy.mailCursorDue(now, mem.written, readMail = messages.isNotEmpty(), lastMailAt = mem.lastMailAt)) {
            prefs.setMailCursor(p, now)
            mem.written = now
        }
        historyId?.takeIf { it != prefs.gmailHistoryId }?.let { prefs.gmailHistoryId = it }
    }

    /**
     * New Gmail message IDs and the history ID to store once they are processed.
     * Normally history.list from the stored ID: only mail added since the last poll, one small request.
     * A search by time is used for the first poll, after a longer pause (a history spanning a whole night would
     * list every mail of it, although only the last 10 minutes matter) and when Google answers 404 because the
     * history ID expired.
     */
    private fun gmailNewIds(token: String, prefs: Prefs, cursor: Long, since: Long, now: Long): Pair<List<String>, String> {
        val start = prefs.gmailHistoryId
        if (start.isNotEmpty() && cursor > 0 && now - cursor < CODE_TTL_MS) {
            try {
                val h = GmailClient.history(token, start)
                return h.messageIds.takeLast(MAX_NEW_MAILS) to (h.historyId ?: start)
            } catch (e: HttpError) {
                if (e.status != 404) throw e
            }
        }
        // Take the mailbox position first, so a mail arriving during the search is still found next time
        val historyId = GmailClient.currentHistoryId(token)
        return GmailClient.newMessageIds(token, since) to historyId
    }

    /**
     * Runs [block] with an access token. On a 401 the token is refreshed once (AuthState.setNeedsTokenRefresh)
     * and [block] retried; a second 401 means the sign-in no longer works and the user must sign in again.
     */
    private fun <T> withFreshToken(p: Provider, generation: Long, block: (String) -> T): T {
        try {
            return block(Accounts.accessToken(this, p, auth))
        } catch (e: HttpError) {
            if (e.status != 401) throw e
        }
        val token = Accounts.accessToken(this, p, auth, forceRefresh = true)
        try {
            return block(token)
        } catch (e: HttpError) {
            if (e.status == 401) throw Accounts.ReauthRequired(p, generation)
            throw e
        }
    }

    private fun remember(key: String) {
        seen += key
        if (seen.size > 500) seen.remove(seen.first())
    }

    // ------------------------------------------------------------------ PC (optional)

    private fun pcLoop() {
        val prefs = Prefs(this)
        var since = System.currentTimeMillis() - 5 * 60_000
        var after = since
        var backoff = 2_000L
        var connected = false
        while (running) {
            if (!prefs.configured) {
                setPc("")
                // Pairing or saving a PC address starts the service again, which ends this wait (see onStartCommand)
                pausePc(IDLE_WAIT_MS)
                continue
            }
            if (!online()) {
                setPc(getString(R.string.sync_offline))
                // The network coming back ends this wait (see [network]), as do the screen turning on and pairing
                pausePc(OFFLINE_WAIT_MS)
                continue
            }
            try {
                if (!connected) {
                    Api(this).recent()
                    connected = true
                    PcLink.synced(this)
                    setPc(getString(R.string.sync_connected))
                }
                val w = Api(this).waitCodes(since, after)
                for (c in w.codes) CodeRepo.add(this, c)
                // Used on another device (or echoed back after this phone reported it): grey out, drop the notification
                for (id in w.used) CodeRepo.markUsed(this, id)
                since = maxOf(since, w.codes.maxOfOrNull { it.receivedAt } ?: since, w.now - 60_000)
                after = w.now
                // In memory after every long poll; the settings only when the link came back or every few minutes
                PcLink.synced(this)
                backoff = 2_000L
                setPc(getString(R.string.sync_connected))
            } catch (e: Exception) {
                connected = false
                PcLink.failed(this, e.message ?: e.javaClass.simpleName)
                setPc(getString(R.string.sync_unreachable))
                sleep(backoff)
                backoff = minOf(backoff * 2, 60_000L)
            }
        }
    }

    // ------------------------------------------------------------------ Status

    /** The main screen shows an account whose last poll failed; it is told only when that changes. */
    private fun setFailing(p: Provider, value: Boolean) {
        val changed = if (value) failing.add(p) else failing.remove(p)
        if (changed) StatusEvents.changed()
    }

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

    /** Same answer as ConnectivityManager.activeNetwork != null, from what [network] reported. */
    private fun online(): Boolean = defaultNetwork != null && !networkBlocked

    private fun sleep(ms: Long) {
        try {
            Thread.sleep(ms)
        } catch (_: InterruptedException) {
        }
    }

    /** Waits up to [ms]; a burst, a sign-in change or the screen turning on ends the wait early (see [wake]). */
    private fun pause(ms: Long) = await(wakeups, ms)

    /** Waits up to [ms] for a pairing (see onStartCommand) or a settings change (see [wake]). */
    private fun pausePc(ms: Long) = await(pcWakeups, ms)

    private fun await(s: Semaphore, ms: Long) {
        try {
            s.tryAcquire(ms, TimeUnit.MILLISECONDS)
            s.drainPermits()
        } catch (_: InterruptedException) {
        }
    }

    override fun onDestroy() {
        running = false
        workers.forEach { it.interrupt() }
        unregisterReceiver(screenOn)
        runCatching { getSystemService(ConnectivityManager::class.java).unregisterNetworkCallback(network) }
        auth.dispose()
        super.onDestroy()
    }

    companion object {
        private const val CODE_TTL_MS = 10 * 60_000L
        private const val RATE_LIMIT_PAUSE_MS = 60_000L

        /**
         * Longest wait of a loop that has nothing to do (no account, screen off without a burst, not paired). The
         * events that give it work end the wait early; this only bounds the delay should one of them be missed.
         */
        private const val IDLE_WAIT_MS = 30 * 60_000L

        /** Longest wait of the PC loop while offline; the network callback normally ends it much earlier. */
        private const val OFFLINE_WAIT_MS = 5 * 60_000L

        /** At most this many new Gmail mails are fetched per poll (same as the search's maxResults). */
        private const val MAX_NEW_MAILS = 15

        private val wakeups = Semaphore(0)
        private val pcWakeups = Semaphore(0)

        /** Accounts whose last mail poll failed (network, rate limit, server error). In memory only, shown in the app. */
        private val failing: MutableSet<Provider> = ConcurrentHashMap.newKeySet()

        fun mailFailing(p: Provider): Boolean = p in failing

        @Volatile var burstUntil = 0L
            private set

        fun start(ctx: Context) {
            ctx.startForegroundService(Intent(ctx, SyncService::class.java))
        }

        /**
         * A code is about to be needed (an OTP field asks for autofill, the app was opened or its notification
         * tapped): poll mail every 3 s for the next 2 minutes.
         */
        fun burst(ctx: Context) {
            burstUntil = PollSchedule.burstUntil(System.currentTimeMillis(), burstUntil)
            wake()
            if (shouldRun(ctx)) runCatching { start(ctx) }
        }

        /** Lets both loops decide again right away, e.g. after a sign-in, a sign-out or a change of the PC settings. */
        fun wake() {
            wakeups.release()
            pcWakeups.release()
        }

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
