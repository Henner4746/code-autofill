package click.henrik.codeautofill

import android.content.Context
import android.net.Uri
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL

/** Connection to the code service on the PC (the companion). */
class Api(private val ctx: Context) {
    private val prefs = Prefs(ctx)

    private fun open(path: String, readTimeoutMs: Int, connectTimeoutMs: Int = 8_000): HttpURLConnection {
        val c = URL(prefs.url + path).openConnection() as HttpURLConnection
        c.connectTimeout = connectTimeoutMs
        c.readTimeout = readTimeoutMs
        c.setRequestProperty("Authorization", "Bearer ${prefs.token}")
        c.setRequestProperty("Accept", "application/json")
        return c
    }

    /** Non-2xx answer; [error] is the companion's stable error code (`{"error":"…","message":"…"}`) if it sent one. */
    class ApiError(val status: Int, val error: String?, message: String) : IllegalStateException(message)

    private fun HttpURLConnection.body(): String {
        val code = responseCode
        val stream = if (code in 200..299) inputStream else errorStream
        val text = stream?.bufferedReader()?.use { it.readText() } ?: ""
        if (code !in 200..299) {
            val error = runCatching { JSONObject(text).optString("error") }.getOrNull()?.takeIf { it.isNotEmpty() }
            throw ApiError(
                code,
                error,
                when {
                    code == 401 -> ctx.getString(R.string.err_token)
                    code == 403 -> ctx.getString(R.string.err_denied)
                    error != null -> ctx.getString(R.string.err_http_code, code, error)
                    else -> ctx.getString(R.string.err_http, code)
                },
            )
        }
        return text
    }

    /** Sends an SMS to the PC; the answer holds the code the companion found, or null. */
    fun postSms(from: String, text: String, receivedAt: Long, connectTimeoutMs: Int = 8_000, readTimeoutMs: Int = 15_000): Code? {
        val c = open("/api/sms", readTimeoutMs, connectTimeoutMs)
        try {
            c.requestMethod = "POST"
            c.doOutput = true
            c.setRequestProperty("Content-Type", "application/json; charset=utf-8")
            val body = JSONObject().put("from", from).put("text", text).put("receivedStamp", receivedAt)
            c.outputStream.use { it.write(body.toString().toByteArray()) }
            val o = JSONObject(c.body())
            return o.optJSONObject("code")?.let { Code.fromJson(it, Services.load(ctx)) }
        } finally {
            c.disconnect()
        }
    }

    /** Quick connection check (returns the current codes). */
    fun recent(): List<Code> {
        val c = open("/api/codes", 10_000)
        try {
            val arr = JSONObject(c.body()).optJSONArray("codes")
            return (0 until (arr?.length() ?: 0)).map { Code.fromJson(arr!!.getJSONObject(it), Services.load(ctx)) }
        } finally {
            c.disconnect()
        }
    }

    /** One answer of [waitCodes]: new codes, PC ids of codes marked used meanwhile, and the next `since`. */
    class Wait(val codes: List<Code>, val used: List<String>, val now: Long)

    /** Long poll: waits up to 45 s for new codes (Gmail/Outlook/SMS) or `used` events. */
    /**
     * [after] is the `now` of the previous answer (server clock); the companion compares it with the time a code reached
     * it. [since] is the older cursor on the codes' own times, still sent for companions that do not know `after`.
     */
    fun waitCodes(since: Long, after: Long): Wait {
        val c = open("/api/wait?since=$since&after=$after", 60_000)
        try {
            val o = JSONObject(c.body())
            val arr = o.optJSONArray("codes")
            val list = (0 until (arr?.length() ?: 0)).map { Code.fromJson(arr!!.getJSONObject(it), Services.load(ctx)) }
            val events = o.optJSONArray("events")
            val used = (0 until (events?.length() ?: 0)).mapNotNull { i ->
                events!!.optJSONObject(i)?.takeIf { it.optString("type") == "used" }?.optString("id")?.takeIf { it.isNotEmpty() }
            }
            return Wait(list, used, o.optLong("now", System.currentTimeMillis()))
        } finally {
            c.disconnect()
        }
    }

    /**
     * Tells the PC that the code with its id [pcId] was used here, so every other device greys it out.
     * Idempotent on the companion. Returns false if the PC no longer knows the code (404 `code_not_found`).
     */
    fun markUsed(pcId: String): Boolean {
        val c = open("/api/codes/${Uri.encode(pcId)}/used", 10_000)
        try {
            c.requestMethod = "POST"
            c.doOutput = true
            c.setFixedLengthStreamingMode(0)
            c.outputStream.close()
            c.body()
            return true
        } catch (e: ApiError) {
            if (e.status == 404) return false
            throw e
        } finally {
            c.disconnect()
        }
    }
}
