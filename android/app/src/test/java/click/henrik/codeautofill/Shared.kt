package click.henrik.codeautofill

import org.json.JSONArray
import org.json.JSONObject
import java.io.File

/**
 * Files shared with the companion (test fixtures, services.json), read from companion/ itself so the app and the
 * companion are always tested against the same cases. build.gradle.kts passes the folder as a system property;
 * the fallback is the path relative to the module directory, where Gradle runs unit tests.
 */
object Shared {
    private val companionDir: File =
        System.getProperty("codehop.companionDir")?.let(::File) ?: File("../../companion")

    fun file(relative: String): File = File(companionDir, relative).also {
        check(it.isFile) { "shared file missing: ${it.absolutePath}" }
    }

    fun text(relative: String): String = file(relative).readText(Charsets.UTF_8)

    /** The "cases" array of a fixture file in companion/test/fixtures. */
    fun cases(name: String): List<JSONObject> {
        val arr = JSONObject(text("test/fixtures/$name")).getJSONArray("cases")
        return (0 until arr.length()).map { arr.getJSONObject(it) }
    }

    val services: Services by lazy { Services.parse(text("src/services.json")) }

    fun strings(a: JSONArray?): List<String> = if (a == null) emptyList() else (0 until a.length()).map { a.getString(it) }

    /** JSON null and a missing key both become null. */
    fun JSONObject.str(key: String): String? = if (!has(key) || isNull(key)) null else getString(key)
}
