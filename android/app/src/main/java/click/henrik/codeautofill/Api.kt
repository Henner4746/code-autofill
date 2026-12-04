package click.henrik.codeautofill

import android.content.Context
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL

/** Verbindung zum Code-Dienst auf dem PC (companion). */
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

    private fun HttpURLConnection.body(): String {
        val code = responseCode
        val stream = if (code in 200..299) inputStream else errorStream
        val text = stream?.bufferedReader()?.use { it.readText() } ?: ""
        if (code !in 200..299) throw IllegalStateException(
            when (code) { 401 -> ctx.getString(R.string.err_token); 403 -> ctx.getString(R.string.err_denied); else -> ctx.getString(R.string.err_http, code) }
        )
        return text
    }

    /** SMS an den PC schicken; Antwort enthält den erkannten Code (oder null). */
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

    /** Schneller Verbindungstest (liefert die aktuellen Codes). */
    fun recent(): List<Code> {
        val c = open("/api/codes", 10_000)
        try {
            val arr = JSONObject(c.body()).optJSONArray("codes")
            return (0 until (arr?.length() ?: 0)).map { Code.fromJson(arr!!.getJSONObject(it), Services.load(ctx)) }
        } finally {
            c.disconnect()
        }
    }

    /** Long-Polling: wartet bis zu 45 s auf neue Codes (Gmail/Outlook/SMS). */
    fun waitCodes(since: Long): Pair<List<Code>, Long> {
        val c = open("/api/wait?since=$since", 60_000)
        try {
            val o = JSONObject(c.body())
            val arr = o.optJSONArray("codes")
            val list = (0 until (arr?.length() ?: 0)).map { Code.fromJson(arr!!.getJSONObject(it), Services.load(ctx)) }
            return list to o.optLong("now", System.currentTimeMillis())
        } finally {
            c.disconnect()
        }
    }
}
