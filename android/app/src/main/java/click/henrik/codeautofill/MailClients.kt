package click.henrik.codeautofill

import android.util.Base64
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder

/** A mail as the code detection needs it. */
data class MailMessage(
    val id: String,
    val from: String,
    val fromName: String,
    val subject: String,
    val text: String,
    val receivedAt: Long,
    val spam: Boolean,
    /** All Authentication-Results headers, topmost first (only the topmost one was written by the user's provider). */
    val authResults: List<String>,
)

class HttpError(val status: Int, msg: String) : Exception(msg)

private fun get(url: String, token: String, headers: Map<String, String> = emptyMap()): JSONObject {
    val c = URL(url).openConnection() as HttpURLConnection
    try {
        c.connectTimeout = 10_000
        c.readTimeout = 20_000
        c.setRequestProperty("Authorization", "Bearer $token")
        c.setRequestProperty("Accept", "application/json")
        headers.forEach { (k, v) -> c.setRequestProperty(k, v) }
        val code = c.responseCode
        val body = (if (code in 200..299) c.inputStream else c.errorStream)?.bufferedReader()?.use { it.readText() } ?: ""
        if (code !in 200..299) throw HttpError(code, "HTTP $code ${body.take(200)}")
        return JSONObject(body)
    } finally {
        c.disconnect()
    }
}

private fun enc(s: String) = URLEncoder.encode(s, "UTF-8")

/** Turns HTML roughly into readable text (for mails without a plain-text part). */
internal fun htmlToText(html: String): String = html
    .replace(Regex("(?is)<(script|style)[^>]*>.*?</\\1>"), " ")
    .replace(Regex("(?i)<br\\s*/?>|</p>|</div>|</tr>|</h\\d>"), "\n")
    .replace(Regex("<[^>]+>"), " ")
    .replace("&nbsp;", " ").replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'")
    .replace(Regex("[ \\t]+"), " ")
    .replace(Regex("\\n\\s*\\n+"), "\n")
    .trim()

/** Gmail REST API (read only, scope gmail.readonly). */
object GmailClient {
    private const val BASE = "https://gmail.googleapis.com/gmail/v1/users/me"

    /** IDs of mails received since [sinceMs] in all folders, spam included (at most 15). */
    fun newMessageIds(token: String, sinceMs: Long): List<String> {
        val q = enc("after:${sinceMs / 1000}")
        val o = get("$BASE/messages?q=$q&includeSpamTrash=true&maxResults=15&fields=messages(id)", token)
        val arr = o.optJSONArray("messages") ?: return emptyList()
        return (0 until arr.length()).map { arr.getJSONObject(it).getString("id") }
    }

    fun message(token: String, id: String): MailMessage = parse(get("$BASE/messages/${enc(id)}?format=full", token))

    /** Current position in the mailbox history, to continue from with [history]. */
    fun currentHistoryId(token: String): String = get("$BASE/profile?fields=historyId", token).getString("historyId")

    /** Mails added since a history ID, oldest first, and the history ID to continue from next time. */
    data class History(val messageIds: List<String>, val historyId: String?)

    /**
     * Mails added since [startHistoryId] (all labels, spam included). Only new mail is returned, so a poll with
     * nothing new is one tiny request. Throws [HttpError] 404 when the ID is too old; then search with
     * [newMessageIds] and start over from [currentHistoryId].
     */
    fun history(token: String, startHistoryId: String): History {
        val ids = LinkedHashSet<String>()
        var historyId: String? = null
        var page: String? = null
        for (i in 0 until MAX_HISTORY_PAGES) {
            val url = "$BASE/history?startHistoryId=${enc(startHistoryId)}&historyTypes=messageAdded" +
                "&fields=${enc("history(messagesAdded(message(id))),historyId,nextPageToken")}" +
                (page?.let { "&pageToken=${enc(it)}" } ?: "")
            val o = get(url, token)
            val parsed = parseHistory(o)
            ids += parsed.messageIds
            historyId = parsed.historyId ?: historyId
            page = o.optString("nextPageToken").ifEmpty { null } ?: break
        }
        return History(ids.toList(), historyId)
    }

    internal fun parseHistory(o: JSONObject): History {
        val ids = mutableListOf<String>()
        val records = o.optJSONArray("history")
        if (records != null) {
            for (i in 0 until records.length()) {
                val added = records.getJSONObject(i).optJSONArray("messagesAdded") ?: continue
                for (j in 0 until added.length()) {
                    added.getJSONObject(j).optJSONObject("message")?.optString("id")?.takeIf { it.isNotEmpty() }?.let { ids += it }
                }
            }
        }
        return History(ids.distinct(), o.optString("historyId").ifEmpty { null })
    }

    private const val MAX_HISTORY_PAGES = 3

    internal fun parse(o: JSONObject): MailMessage {
        val payload = o.optJSONObject("payload") ?: JSONObject()
        val headers = payload.optJSONArray("headers")
        fun header(name: String): String {
            if (headers == null) return ""
            for (i in 0 until headers.length()) {
                val h = headers.getJSONObject(i)
                if (h.optString("name").equals(name, true)) return h.optString("value")
            }
            return ""
        }
        val fromRaw = header("From")
        val addr = Regex("<([^>]+)>").find(fromRaw)?.groupValues?.get(1) ?: fromRaw.trim()
        val name = fromRaw.substringBefore('<').trim().trim('"').ifEmpty { addr }
        var plain = ""
        var html = ""
        fun walk(part: JSONObject) {
            val mime = part.optString("mimeType")
            val data = part.optJSONObject("body")?.optString("data").orEmpty()
            if (data.isNotEmpty()) {
                val text = String(Base64.decode(data, Base64.URL_SAFE or Base64.NO_WRAP or Base64.NO_PADDING), Charsets.UTF_8)
                if (mime == "text/plain" && plain.isEmpty()) plain = text
                if (mime == "text/html" && html.isEmpty()) html = text
            }
            part.optJSONArray("parts")?.let { ps -> for (i in 0 until ps.length()) walk(ps.getJSONObject(i)) }
        }
        walk(payload)
        val labels = o.optJSONArray("labelIds")
        val spam = labels != null && (0 until labels.length()).any { labels.getString(it) == "SPAM" }
        return MailMessage(
            id = o.optString("id"),
            from = addr,
            fromName = name,
            subject = header("Subject"),
            text = plain.ifEmpty { htmlToText(html) }.ifEmpty { o.optString("snippet") },
            receivedAt = o.optString("internalDate").toLongOrNull() ?: System.currentTimeMillis(),
            spam = spam,
            authResults = MailAuth.authResultsFrom(headers),
        )
    }
}

/** Microsoft Graph (Outlook.com/Hotmail, read only, scope Mail.Read): inbox and junk folder. */
object GraphClient {
    private const val BASE = "https://graph.microsoft.com/v1.0/me/mailFolders"

    fun newMessages(token: String, sinceMs: Long): List<MailMessage> {
        val since = java.time.Instant.ofEpochMilli(sinceMs).toString()
        val out = mutableListOf<MailMessage>()
        for (folder in listOf("inbox", "junkemail")) {
            val url = "$BASE/$folder/messages?\$filter=${enc("receivedDateTime ge $since")}" +
                "&\$orderby=${enc("receivedDateTime desc")}&\$top=10&\$select=id,subject,from,receivedDateTime,body,internetMessageHeaders"
            val o = get(url, token, mapOf("Prefer" to "outlook.body-content-type=\"text\""))
            val arr = o.optJSONArray("value") ?: continue
            for (i in 0 until arr.length()) out += parse(arr.getJSONObject(i), folder == "junkemail")
        }
        return out
    }

    internal fun parse(m: JSONObject, spam: Boolean): MailMessage {
        val ea = m.optJSONObject("from")?.optJSONObject("emailAddress")
        val body = m.optJSONObject("body")
        val content = body?.optString("content").orEmpty()
        return MailMessage(
            id = m.optString("id"),
            from = ea?.optString("address").orEmpty(),
            fromName = ea?.optString("name").orEmpty(),
            subject = m.optString("subject"),
            text = if (body?.optString("contentType") == "html") htmlToText(content) else content,
            receivedAt = runCatching { java.time.Instant.parse(m.optString("receivedDateTime")).toEpochMilli() }
                .getOrDefault(System.currentTimeMillis()),
            spam = spam,
            // Returned only because of $select; missing for some mails Microsoft delivers internally
            authResults = MailAuth.authResultsFrom(m.optJSONArray("internetMessageHeaders")),
        )
    }
}
