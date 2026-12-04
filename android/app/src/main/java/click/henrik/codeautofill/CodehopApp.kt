package click.henrik.codeautofill

import android.app.Application
import kotlin.concurrent.thread

/**
 * Loads the native library (codehop-android, through JNA) on a background thread as soon as the process starts,
 * so the activity, the SMS receiver, the autofill service and the tile find it ready instead of loading it on the
 * main thread. A caller that comes first simply waits for the load to finish.
 */
class CodehopApp : Application() {
    override fun onCreate() {
        super.onCreate()
        thread(name = "native-load") { CodeRepo.book }
    }
}
