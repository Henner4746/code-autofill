package click.henrik.codeautofill

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.job.JobInfo
import android.app.job.JobScheduler
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.os.Build
import click.henrik.codeautofill.core.UpdateCheckException
import click.henrik.codeautofill.core.UpdateJob
import click.henrik.codeautofill.core.UpdateOutcome
import click.henrik.codeautofill.core.Updater
import click.henrik.codeautofill.core.clearUpdateDownloads
import click.henrik.codeautofill.core.updateJobDue
import click.henrik.codeautofill.core.updateSchedule
import java.io.File
import java.security.MessageDigest
import java.security.SecureRandom

/**
 * Whether this build may update itself from GitHub. Pure, so the decision is unit-tested (UpdateGateTest).
 *
 * Only the APK signed with the project's release key updates itself: F-Droid signs its builds with its own key and
 * updates them itself, debug builds are signed with a debug key and must not be replaced by a release, and the
 * F-Droid recipe also turns the updater off at build time (`-Pcodehop.updater=false`, [BuildConfig.UPDATER]).
 */
object UpdateGate {
    /**
     * SHA-256 of the release signing certificate (CN=Code Autofill, O=Henner4746). Public: it is also
     * `AllowedAPKSigningKeys` in store/fdroid/click.henrik.codeautofill.yml and printed by
     * `apksigner verify --print-certs` for every release APK.
     */
    const val RELEASE_CERT_SHA256 = "8340d8a06e699c7bae96b2b749b75f02560ce2c5d91a1ced2c80b2ddf83dc87d"

    /**
     * True when the updater is built in ([updaterBuild]), the app is not debuggable, and it is signed by exactly one
     * certificate whose SHA-256 is [releaseSha256].
     */
    fun allows(updaterBuild: Boolean, debuggable: Boolean, signers: List<ByteArray>, releaseSha256: String = RELEASE_CERT_SHA256): Boolean {
        if (!updaterBuild || debuggable) return false
        val only = signers.singleOrNull() ?: return false
        return sha256Hex(only) == releaseSha256.lowercase()
    }

    fun sha256Hex(bytes: ByteArray): String =
        MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }

    /** The certificates the installed APK is signed with (the current one; several only for multi-signer APKs). */
    @Suppress("DEPRECATION")
    fun signers(ctx: Context): List<ByteArray> {
        val pm = ctx.packageManager
        val info = if (Build.VERSION.SDK_INT >= 33) {
            pm.getPackageInfo(ctx.packageName, PackageManager.PackageInfoFlags.of(PackageManager.GET_SIGNING_CERTIFICATES.toLong()))
        } else {
            pm.getPackageInfo(ctx.packageName, PackageManager.GET_SIGNING_CERTIFICATES)
        }
        val signing = info.signingInfo ?: return emptyList()
        val certs = if (signing.hasMultipleSigners()) {
            signing.apkContentsSigners?.toList()
        } else {
            // In the order of rotation: the current certificate is the last one
            signing.signingCertificateHistory?.takeLast(1)
        }
        return certs.orEmpty().map { it.toByteArray() }
    }
}

/** Which jobs to schedule. Pure, unit-tested (UpdateGateTest). */
object UpdateJobs {
    const val FIRST = 7001
    const val DAILY = 7002
    const val FALLBACK = 7003
    val ALL = listOf(FIRST, DAILY, FALLBACK)

    /**
     * The jobs to schedule now, given the ids already pending. The one-off first check is (re)scheduled after an
     * install or update ([afterInstall]); the periodic ones only when missing, because scheduling a periodic job
     * again starts its period over.
     */
    fun toSchedule(pending: Set<Int>, afterInstall: Boolean): List<Int> = buildList {
        if (afterInstall) add(FIRST)
        if (DAILY !in pending) add(DAILY)
        if (FALLBACK !in pending) add(FALLBACK)
    }

    fun of(id: Int): UpdateJob? = when (id) {
        FIRST -> UpdateJob.FIRST
        DAILY -> UpdateJob.DAILY
        FALLBACK -> UpdateJob.FALLBACK
        else -> null
    }
}

/** What the last check found, as the main screen shows it. */
enum class UpdateResult { NONE, UP_TO_DATE, READY, NO_APK, RATE_LIMITED, OFFLINE, FAILED }

/**
 * Updates of the APK distributed on GitHub (see rust/crates/codehop-android/src/update.rs for the check itself).
 *
 * A daily JobScheduler job ([UpdateJobService]) asks GitHub for the latest release, preferably over an unmetered
 * network and not on low battery; the native [Updater] verifies the signed manifest, downloads the APK into the
 * cache and checks its hash. Then a notification offers it, and one tap installs it through [UpdateActivity] and the
 * system's package installer, which itself checks that the APK carries the installed app's signing certificate.
 * "Check for updates" on the main screen runs the same check at once. Nothing of this exists for F-Droid and debug
 * builds ([enabled]).
 */
object Updates {
    /** Cached gate: the signature cannot change while the process runs. */
    @Volatile private var gate: Boolean? = null

    /** A check is running (job or button); the main screen shows it. */
    @Volatile var checking = false
        private set

    fun enabled(ctx: Context): Boolean = gate ?: run {
        val debuggable = BuildConfig.DEBUG || (ctx.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE) != 0
        val signers = if (BuildConfig.UPDATER && !debuggable) runCatching { UpdateGate.signers(ctx) }.getOrDefault(emptyList()) else emptyList()
        UpdateGate.allows(BuildConfig.UPDATER, debuggable, signers).also { gate = it }
    }

    fun downloadDir(ctx: Context) = File(ctx.cacheDir, "updates")

    private fun state(ctx: Context) = ctx.applicationContext.getSharedPreferences("updates", Context.MODE_PRIVATE)

    /** When the last check ran and when one last succeeded (epoch ms, 0 = never). */
    fun lastCheck(ctx: Context): Long = state(ctx).getLong("lastCheck", 0)
    fun lastSuccess(ctx: Context): Long = state(ctx).getLong("lastSuccess", 0)
    fun result(ctx: Context): UpdateResult =
        runCatching { UpdateResult.valueOf(state(ctx).getString("result", null) ?: "NONE") }.getOrDefault(UpdateResult.NONE)

    /** The version of the last result (latest release, or the update that is ready), or the error text. */
    fun detail(ctx: Context): String = state(ctx).getString("detail", "") ?: ""

    /** The version of the downloaded update, without looking at the file (for the main screen); null when none. */
    fun readyVersion(ctx: Context): String? = state(ctx).getString("readyVersion", null)

    /** The verified APK waiting to be installed, or null. */
    class Ready(val version: String, val path: String, val sha256: String, val size: Long)

    fun ready(ctx: Context): Ready? {
        val s = state(ctx)
        val version = s.getString("readyVersion", null) ?: return null
        val path = s.getString("readyPath", null) ?: return null
        val sha = s.getString("readySha", null) ?: return null
        return Ready(version, path, sha, s.getLong("readySize", 0)).takeIf { File(path).isFile }
    }

    /**
     * At every process start (on a background thread) and when the user turns automatic checks on: schedules the
     * jobs that are missing, or cancels them all when this build has no updater or the user turned it off. The
     * first start after an install also schedules the one-off check about an hour later.
     */
    fun ensureScheduled(ctx: Context) {
        if (!enabled(ctx) || !Prefs(ctx).updateAuto) {
            cancelJobs(ctx)
            return
        }
        val s = state(ctx)
        val firstStart = s.getLong("since", 0) == 0L
        if (firstStart) s.edit().putLong("since", System.currentTimeMillis()).apply()
        schedule(ctx, firstStart)
    }

    /** The app was updated (MY_PACKAGE_REPLACED): the downloaded APK is installed now; check again in about an hour. */
    fun packageReplaced(ctx: Context) {
        if (!enabled(ctx)) return
        clearUpdateDownloads(downloadDir(ctx).path)
        clearReady(ctx)
        if (Prefs(ctx).updateAuto) schedule(ctx, afterInstall = true)
    }

    private fun schedule(ctx: Context, afterInstall: Boolean) {
        val js = ctx.getSystemService(JobScheduler::class.java) ?: return
        val pending = js.allPendingJobs.map { it.id }.toSet()
        val timing = updateSchedule(seed(ctx))
        val service = ComponentName(ctx, UpdateJobService::class.java)
        for (id in UpdateJobs.toSchedule(pending, afterInstall)) {
            val b = JobInfo.Builder(id, service)
                .setRequiresBatteryNotLow(true)
                .setPersisted(true)
            when (id) {
                UpdateJobs.FIRST -> b.setMinimumLatency(timing.firstDelayMs).setRequiredNetworkType(JobInfo.NETWORK_TYPE_UNMETERED)
                UpdateJobs.DAILY -> b.setPeriodic(timing.dailyPeriodMs, timing.dailyFlexMs).setRequiredNetworkType(JobInfo.NETWORK_TYPE_UNMETERED)
                // Phones that are rarely on Wi-Fi: any network, but only when no check succeeded for days
                else -> b.setPeriodic(timing.fallbackPeriodMs, timing.fallbackFlexMs).setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
            }
            js.schedule(b.build())
        }
    }

    fun cancelJobs(ctx: Context) {
        val js = ctx.getSystemService(JobScheduler::class.java) ?: return
        for (id in UpdateJobs.ALL) js.cancel(id)
    }

    /** A random number saved once per install, so installs spread their first check (see the Rust `update_schedule`). */
    private fun seed(ctx: Context): Long {
        val s = state(ctx)
        if (s.contains("seed")) return s.getLong("seed", 0)
        return SecureRandom().nextLong().also { s.edit().putLong("seed", it).apply() }
    }

    /** A new updater for the installed version, talking to [BuildConfig.UPDATE_API] (api.github.com in releases). */
    fun updater(): Updater = Updater(BuildConfig.UPDATE_API, BuildConfig.VERSION_NAME, BuildConfig.VERSION_CODE.toLong())

    /**
     * Runs one check (blocking; on a background thread). For a [job] it first asks whether the job is due at all
     * (a check through the button counts, see the Rust `update_job_due`); `job == null` is the button. Records the
     * result, posts the notification when an update is ready, and tells the main screen.
     */
    fun check(ctx: Context, job: UpdateJob?, updater: Updater) {
        val app = ctx.applicationContext
        val now = System.currentTimeMillis()
        if (job != null && !updateJobDue(job, now, lastCheck(app), lastSuccess(app))) return
        checking = true
        StatusEvents.changed()
        try {
            val e = state(app).edit().putLong("lastCheck", now)
            try {
                val outcome = updater.check(downloadDir(app).path)
                e.putLong("lastSuccess", now)
                when (outcome) {
                    is UpdateOutcome.UpToDate -> e.result(UpdateResult.UP_TO_DATE, outcome.latest).clearReady()
                    is UpdateOutcome.NoApk -> e.result(UpdateResult.NO_APK, outcome.version).clearReady()
                    is UpdateOutcome.Ready -> {
                        val u = outcome.update
                        e.result(UpdateResult.READY, u.version)
                            .putString("readyVersion", u.version)
                            .putString("readyPath", u.path)
                            .putString("readySha", u.sha256)
                            .putLong("readySize", u.size)
                    }
                }
                e.apply()
                if (outcome is UpdateOutcome.Ready) notifyReady(app, outcome.update.version) else cancelNotification(app)
            } catch (x: UpdateCheckException) {
                when (x) {
                    is UpdateCheckException.Cancelled -> return
                    is UpdateCheckException.RateLimited -> e.result(UpdateResult.RATE_LIMITED, "")
                    is UpdateCheckException.Network -> e.result(UpdateResult.OFFLINE, x.reason)
                    else -> e.result(UpdateResult.FAILED, x.message ?: x.javaClass.simpleName)
                }
                e.apply()
            }
        } finally {
            checking = false
            StatusEvents.changed()
        }
    }

    private fun android.content.SharedPreferences.Editor.result(r: UpdateResult, detail: String) =
        putString("result", r.name).putString("detail", detail)

    private fun android.content.SharedPreferences.Editor.clearReady() =
        remove("readyVersion").remove("readyPath").remove("readySha").remove("readySize")

    /** Forgets the ready update (installed, or the file turned out damaged). */
    fun clearReady(ctx: Context) {
        val s = state(ctx)
        val e = s.edit().clearReady()
        if (s.getString("result", null) == UpdateResult.READY.name) e.result(UpdateResult.NONE, "")
        e.apply()
        cancelNotification(ctx)
    }

    // ------------------------------------------------ Notification

    private const val CH_UPDATES = "updates"

    private fun notifyReady(ctx: Context, version: String) {
        val nm = ctx.getSystemService(NotificationManager::class.java) ?: return
        nm.createNotificationChannel(
            NotificationChannel(CH_UPDATES, ctx.getString(R.string.ch_updates_name), NotificationManager.IMPORTANCE_LOW).apply {
                description = ctx.getString(R.string.ch_updates_desc)
                setShowBadge(false)
            },
        )
        val install = PendingIntent.getActivity(
            ctx, NotificationIds.UPDATE, Intent(ctx, UpdateActivity::class.java), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val n = Notification.Builder(ctx, CH_UPDATES)
            .setSmallIcon(R.drawable.ic_stat_code)
            .setContentTitle(ctx.getString(R.string.update_ready_title, version))
            .setContentText(ctx.getString(R.string.update_ready_text))
            .setContentIntent(install)
            .setAutoCancel(true)
            .setOnlyAlertOnce(true)
            .build()
        nm.notify(NotificationIds.UPDATE, n)
    }

    private fun cancelNotification(ctx: Context) {
        ctx.getSystemService(NotificationManager::class.java)?.cancel(NotificationIds.UPDATE)
    }
}
