package click.henrik.codeautofill

import android.app.Activity
import android.app.AlertDialog
import android.app.PendingIntent
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.widget.Toast
import click.henrik.codeautofill.core.verifyUpdateFile
import java.io.File
import java.io.FileInputStream
import kotlin.concurrent.thread

/**
 * The tap on "Codehop X.Y.Z is ready": installs the downloaded APK through a PackageInstaller session. Has no screen
 * of its own (transparent); what the user sees is the system's install prompt, and before the first update the
 * explanation for "Install unknown apps", which Android asks for once.
 *
 * Runs in a task of its own (singleTask), so the installer's status always comes back to this instance
 * ([onNewIntent]), also while the system's prompt is on top of it. Android checks that the APK is signed with the
 * installed app's certificate and has a higher versionCode; the app's data stays.
 */
class UpdateActivity : Activity() {
    private val main = Handler(Looper.getMainLooper())

    /** Sent to the settings page for "Install unknown apps"; looked at again when the user comes back. */
    private var waitingForPermission = false

    /** The session is committed; the installer's status decides how this ends. */
    private var committed = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        waitingForPermission = savedInstanceState?.getBoolean(STATE_WAITING) ?: false
        committed = savedInstanceState?.getBoolean(STATE_COMMITTED) ?: false
        when {
            intent?.action == ACTION_STATUS -> status(intent)
            savedInstanceState == null -> start()
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        if (intent.action == ACTION_STATUS) status(intent) else if (!committed && !waitingForPermission) start()
    }

    /** Back from the system's prompt: its status normally arrives at once; never stay as an invisible window. */
    private val giveUp = Runnable { finish() }

    override fun onResume() {
        super.onResume()
        if (committed) main.postDelayed(giveUp, 5_000)
        if (waitingForPermission) {
            waitingForPermission = false
            if (packageManager.canRequestPackageInstalls()) {
                install()
            } else {
                done(getString(R.string.update_not_allowed))
            }
        }
    }

    override fun onPause() {
        main.removeCallbacks(giveUp)
        super.onPause()
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putBoolean(STATE_WAITING, waitingForPermission)
        outState.putBoolean(STATE_COMMITTED, committed)
    }

    private fun start() {
        if (!Updates.enabled(this) || Updates.ready(this) == null) {
            done(getString(R.string.update_none))
            return
        }
        if (packageManager.canRequestPackageInstalls()) {
            install()
            return
        }
        AlertDialog.Builder(this)
            .setTitle(R.string.update_permission_title)
            .setMessage(R.string.update_permission_text)
            .setPositiveButton(R.string.update_open_settings) { _, _ ->
                waitingForPermission = true
                try {
                    startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:$packageName")))
                } catch (_: ActivityNotFoundException) {
                    waitingForPermission = false
                    done(getString(R.string.update_not_allowed))
                }
            }
            .setNegativeButton(android.R.string.cancel) { _, _ -> finish() }
            .setOnCancelListener { finish() }
            .show()
    }

    /** Checks the file once more (size and SHA-256 as signed), then hands it to a new installer session. */
    private fun install() {
        val ready = Updates.ready(this)
        if (ready == null) {
            done(getString(R.string.update_none))
            return
        }
        val app = applicationContext
        thread(name = "update-install") {
            val error = try {
                if (!verifyUpdateFile(ready.path, ready.sha256, ready.size)) {
                    File(ready.path).delete()
                    Updates.clearReady(app)
                    getString(R.string.update_damaged)
                } else {
                    commit(File(ready.path))
                    null
                }
            } catch (e: Exception) {
                getString(R.string.update_install_failed, e.message ?: e.javaClass.simpleName)
            }
            main.post { if (error != null) done(error) else committed = true }
        }
    }

    private fun commit(apk: File) {
        val installer = packageManager.packageInstaller
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(packageName)
            setSize(apk.length())
            setInstallReason(PackageManager.INSTALL_REASON_USER)
        }
        val id = installer.createSession(params)
        installer.openSession(id).use { session ->
            try {
                session.openWrite("base.apk", 0, apk.length()).use { out ->
                    FileInputStream(apk).use { it.copyTo(out) }
                    session.fsync(out)
                }
                // Mutable: the installer adds the status and, for the prompt, the intent to start
                val status = PendingIntent.getActivity(
                    this, 0, Intent(this, UpdateActivity::class.java).setAction(ACTION_STATUS),
                    PendingIntent.FLAG_MUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
                )
                session.commit(status.intentSender)
            } catch (e: Exception) {
                session.abandon()
                throw e
            }
        }
    }

    private fun status(i: Intent) {
        when (val s = i.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                val confirm = if (Build.VERSION.SDK_INT >= 33) {
                    i.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java)
                } else {
                    @Suppress("DEPRECATION")
                    i.getParcelableExtra(Intent.EXTRA_INTENT)
                }
                if (confirm == null) {
                    done(getString(R.string.update_install_failed, "no prompt"))
                    return
                }
                committed = true
                try {
                    startActivity(confirm)
                } catch (e: ActivityNotFoundException) {
                    done(getString(R.string.update_install_failed, e.message ?: "no installer"))
                }
            }
            // The app is replaced right away; MY_PACKAGE_REPLACED cleans up (Updates.packageReplaced)
            PackageInstaller.STATUS_SUCCESS -> finish()
            PackageInstaller.STATUS_FAILURE_ABORTED -> finish()
            else -> {
                val message = i.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE) ?: "status $s"
                done(getString(R.string.update_install_failed, message))
            }
        }
    }

    private fun done(message: String) {
        Toast.makeText(this, message, Toast.LENGTH_LONG).show()
        finish()
    }

    private companion object {
        const val ACTION_STATUS = "click.henrik.codeautofill.UPDATE_STATUS"
        const val STATE_WAITING = "waitingForPermission"
        const val STATE_COMMITTED = "committed"
    }
}
