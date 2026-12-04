package click.henrik.codeautofill

import android.app.job.JobParameters
import android.app.job.JobService
import click.henrik.codeautofill.core.Updater
import java.util.concurrent.ConcurrentHashMap
import kotlin.concurrent.thread

/**
 * The update jobs (see [Updates] and [UpdateJobs]): one check about an hour after an install or update, a daily one
 * on an unmetered network, and every three days one on any network when the daily one could not succeed. The check
 * runs on a thread of its own; when Android stops the job (the network or the battery changed) the native check is
 * cancelled and deletes its partial download, and the job is tried again later.
 */
class UpdateJobService : JobService() {
    private val running = ConcurrentHashMap<Int, Updater>()

    override fun onStartJob(params: JobParameters): Boolean {
        val job = UpdateJobs.of(params.jobId) ?: return false
        if (!Updates.enabled(this) || !Prefs(this).updateAuto) {
            Updates.cancelJobs(this)
            return false
        }
        val app = applicationContext
        thread(name = "update-check") {
            val updater = Updates.updater()
            running[params.jobId] = updater
            try {
                Updates.check(app, job, updater)
            } finally {
                running.remove(params.jobId)
                updater.close()
                jobFinished(params, false)
            }
        }
        return true
    }

    override fun onStopJob(params: JobParameters): Boolean {
        running[params.jobId]?.cancel()
        // Try again later
        return true
    }
}
