package click.henrik.codeautofill

import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.os.Build
import android.os.IBinder
import java.util.Date
import kotlin.concurrent.thread

/**
 * Wartet per Long-Polling auf neue Codes vom PC (Gmail, Outlook, SMS).
 * Kein Push-Dienst von Google nötig – alles bleibt im eigenen Netz.
 */
class SyncService : Service() {
    @Volatile private var running = false
    @Volatile private var current = ""
    @Volatile private var connected = false
    private var worker: Thread? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // Bei erneutem Start den aktuellen Stand anzeigen, nicht wieder "Verbinde …"
        val n = Notifier.syncNotification(this, current.ifEmpty { getString(R.string.sync_connecting) })
        if (Build.VERSION.SDK_INT >= 34) {
            startForeground(Notifier.SYNC_ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
        } else {
            startForeground(Notifier.SYNC_ID, n)
        }
        if (!running) {
            running = true
            worker = thread(name = "code-sync") { loop() }
        }
        return START_STICKY
    }

    private fun loop() {
        val prefs = Prefs(this)
        var since = System.currentTimeMillis() - 5 * 60_000
        var backoff = 2_000L
        var lastText = ""
        val fmt = android.text.format.DateFormat.getTimeFormat(this)
        while (running) {
            if (!prefs.configured) {
                status(getString(R.string.sync_unpaired), lastText).also { lastText = it }
                Thread.sleep(10_000)
                continue
            }
            if (!online()) {
                status(getString(R.string.sync_offline), lastText).also { lastText = it }
                Thread.sleep(15_000)
                continue
            }
            try {
                if (!connected) {
                    // Erst kurz prüfen, ob der PC erreichbar ist – dann sofort "Verbunden" anzeigen
                    Api(this).recent()
                    connected = true
                    prefs.lastSync = System.currentTimeMillis()
                    prefs.lastError = ""
                    lastText = status(getString(R.string.sync_connected, fmt.format(Date())), lastText)
                }
                val (codes, now) = Api(this).waitCodes(since)
                for (c in codes) CodeRepo.add(this, c)
                since = maxOf(since, codes.maxOfOrNull { it.receivedAt } ?: since, now - 60_000)
                prefs.lastSync = System.currentTimeMillis()
                prefs.lastError = ""
                backoff = 2_000L
                lastText = status(getString(R.string.sync_connected, fmt.format(Date())), lastText)
            } catch (e: Exception) {
                prefs.lastError = e.message ?: e.javaClass.simpleName
                connected = false
                lastText = status(getString(R.string.sync_unreachable), lastText)
                Thread.sleep(backoff)
                backoff = minOf(backoff * 2, 60_000L)
            }
        }
    }

    private fun status(text: String, last: String): String {
        current = text
        if (text != last) Notifier.updateSync(this, text)
        return text
    }

    private fun online(): Boolean {
        val cm = getSystemService(ConnectivityManager::class.java)
        return cm.activeNetwork != null
    }

    override fun onDestroy() {
        running = false
        worker?.interrupt()
        super.onDestroy()
    }

    companion object {
        fun start(ctx: Context) {
            ctx.startForegroundService(Intent(ctx, SyncService::class.java))
        }
    }
}
