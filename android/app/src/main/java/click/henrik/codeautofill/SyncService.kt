package click.henrik.codeautofill

import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import java.util.Date
import kotlin.concurrent.thread

/**
 * Holt Codes im Hintergrund:
 *  - direkt aus Gmail / Outlook (nach Anmeldung in der App) – alle 15 s bei eingeschaltetem Bildschirm,
 *    alle 3 s für 3 Minuten, sobald ein Code-Feld oder die App geöffnet wird ("Burst");
 *  - optional vom eigenen PC (Long-Polling), falls die App mit dem PC-Dienst gekoppelt ist.
 * Kein Server eines Dritten: Mails werden direkt bei Google/Microsoft gelesen und nur auf dem Gerät ausgewertet.
 */
class SyncService : Service() {
    @Volatile private var running = false
    @Volatile private var mailStatus = ""
    @Volatile private var pcStatus = ""
    @Volatile private var shown = ""
    private val workers = mutableListOf<Thread>()
    private val seen = LinkedHashSet<String>()
    private val reauthNotified = mutableSetOf<Provider>()
    private val fmt by lazy { android.text.format.DateFormat.getTimeFormat(this) }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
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
        while (running) {
            val accounts = Provider.entries.filter { Accounts.isSignedIn(this, it) }
            if (accounts.isEmpty()) {
                setMail("")
                sleep(5_000)
                continue
            }
            val fast = System.currentTimeMillis() < burstUntil
            if (!online() || (!pm.isInteractive && !fast)) {
                sleep(10_000)
                continue
            }
            var found = false
            val ok = mutableListOf<String>()
            for (p in accounts) {
                try {
                    found = pollProvider(p, prefs) || found
                    ok += p.label
                    reauthNotified.remove(p)
                } catch (e: Accounts.ReauthRequired) {
                    if (reauthNotified.add(p)) Notifier.showReauth(this, p)
                } catch (e: HttpError) {
                    if (e.status == 429) sleep(30_000)
                } catch (e: Exception) {
                    // Netzfehler: beim nächsten Durchlauf erneut versuchen
                }
            }
            setMail(if (ok.isEmpty()) getString(R.string.sync_mail_error) else getString(R.string.sync_mail_ready, ok.joinToString(", ")))
            if (found) burstUntil = 0 // Code gefunden: schnelles Abfragen beenden
            sleep(if (System.currentTimeMillis() < burstUntil) 3_000 else 15_000)
        }
    }

    /** @return true, wenn ein neuer Code gefunden wurde */
    private fun pollProvider(p: Provider, prefs: Prefs): Boolean {
        val now = System.currentTimeMillis()
        val since = maxOf(prefs.mailCursor(p), now - 10 * 60_000) - 60_000 // 1 Min. Überlappung
        val token = Accounts.accessToken(this, p)
        val messages = when (p) {
            Provider.GOOGLE -> GmailClient.newMessageIds(token, since)
                .filter { !seen.contains("${p.id}:$it") }
                .map { GmailClient.message(token, it) }
            Provider.MICROSOFT -> GraphClient.newMessages(token, since).filter { !seen.contains("${p.id}:${it.id}") }
        }
        var found = false
        val services = Services.load(this)
        for (m in messages) {
            remember("${p.id}:${m.id}")
            if (now - m.receivedAt > 10 * 60_000) continue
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
                    "$source-${m.id}", r.code, source, name, m.from, m.receivedAt, m.receivedAt + 10 * 60_000,
                    trust = v.trust, finance = v.finance,
                ),
            )
            found = true
        }
        prefs.setMailCursor(p, now)
        return found
    }

    private fun remember(key: String) {
        seen += key
        if (seen.size > 500) seen.remove(seen.first())
    }

    // ------------------------------------------------------------------ PC (optional)

    private fun pcLoop() {
        val prefs = Prefs(this)
        var since = System.currentTimeMillis() - 5 * 60_000
        var backoff = 2_000L
        var connected = false
        while (running) {
            if (!prefs.configured) {
                setPc("")
                sleep(10_000)
                continue
            }
            if (!online()) {
                setPc(getString(R.string.sync_offline))
                sleep(15_000)
                continue
            }
            try {
                if (!connected) {
                    Api(this).recent()
                    connected = true
                    prefs.lastSync = System.currentTimeMillis()
                    prefs.lastError = ""
                    setPc(getString(R.string.sync_connected, fmt.format(Date())))
                }
                val (codes, now) = Api(this).waitCodes(since)
                for (c in codes) CodeRepo.add(this, c)
                since = maxOf(since, codes.maxOfOrNull { it.receivedAt } ?: since, now - 60_000)
                prefs.lastSync = System.currentTimeMillis()
                prefs.lastError = ""
                backoff = 2_000L
                setPc(getString(R.string.sync_connected, fmt.format(Date())))
            } catch (e: Exception) {
                connected = false
                prefs.lastError = e.message ?: e.javaClass.simpleName
                setPc(getString(R.string.sync_unreachable))
                sleep(backoff)
                backoff = minOf(backoff * 2, 60_000L)
            }
        }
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

    @Synchronized
    private fun render() {
        val text = listOf(mailStatus, pcStatus.takeIf { it.isNotEmpty() }?.let { getString(R.string.sync_pc_prefix, it) })
            .filter { !it.isNullOrEmpty() }
            .joinToString(" · ")
            .ifEmpty { getString(R.string.sync_idle) }
        if (text != shown) {
            shown = text
            Notifier.updateSync(this, text)
        }
    }

    private fun online(): Boolean = getSystemService(ConnectivityManager::class.java).activeNetwork != null

    private fun sleep(ms: Long) {
        try {
            Thread.sleep(ms)
        } catch (_: InterruptedException) {
        }
    }

    override fun onDestroy() {
        running = false
        workers.forEach { it.interrupt() }
        super.onDestroy()
    }

    companion object {
        @Volatile var burstUntil = 0L

        fun start(ctx: Context) {
            ctx.startForegroundService(Intent(ctx, SyncService::class.java))
        }

        /** Code wird gleich gebraucht (App oder Code-Feld geöffnet): 3 Minuten lang alle 3 s abfragen. */
        fun burst(ctx: Context) {
            burstUntil = System.currentTimeMillis() + 3 * 60_000
            if (shouldRun(ctx)) runCatching { start(ctx) }
        }

        fun shouldRun(ctx: Context) = Accounts.anySignedIn(ctx) || Prefs(ctx).configured
    }
}
