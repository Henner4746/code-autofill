package click.henrik.codeautofill

import android.content.Context
import org.json.JSONArray

/** One entry of the shared service list (companion/src/services.json, copied into the app's assets at build time). */
data class Service(
    val id: String,
    val name: String,
    /** Sites the user signs in on (registrable domains). */
    val domains: List<String>,
    /** Domains the service sends mail from. */
    val mailDomains: List<String>,
    val smsSenders: List<String>,
    val keywords: List<String>,
    /** Bank or payment service: its codes often confirm payments, so they are never auto-copied. */
    val finance: Boolean,
)

/** Result of looking up where a code came from. */
data class Origin(val service: Service?, val domains: List<String>)

/**
 * Kotlin port of the lookups in companion/src/services.js: sender domain or SMS sender -> service -> sign-in domains.
 * Pure functions; [load] reads the list once from the assets.
 */
class Services(list: List<Service>) {
    val all: List<Service>

    init {
        // Ambiguous SMS senders (the same name for two services) are dropped instead of guessed, as in the companion
        val owners = HashMap<String, String?>()
        for (s in list) for (x in s.smsSenders) {
            val k = alnum(x)
            owners[k] = if (owners.containsKey(k) && owners[k] != s.id) null else s.id
        }
        all = list.map { s -> s.copy(smsSenders = s.smsSenders.filter { owners[alnum(it)] == s.id }) }
    }

    fun byId(id: String?): Service? = if (id.isNullOrEmpty()) null else all.firstOrNull { it.id == id }

    /**
     * Service for a host or domain. The most specific listed entry wins ("signin.aws.amazon.com" -> AWS, not Amazon),
     * but the search never climbs above the registrable domain, so "co.uk" or "evil.io" can never pick a service.
     */
    fun byDomain(domain: String?): Service? {
        val d = Domains.registrable(domain) ?: return null
        val host = Domains.clean(domain!!)
        val labels = if (host.endsWith(".$d")) host.removeSuffix(".$d").split('.') else emptyList()
        for (i in 0..labels.size) {
            val candidate = (labels.subList(i, labels.size) + d).joinToString(".")
            all.firstOrNull { candidate in it.domains || candidate in it.mailDomains }?.let { return it }
        }
        return null
    }

    fun bySmsSender(sender: String?): Service? {
        val s = alnum(sender.orEmpty().trim().lowercase())
        if (s.isEmpty() || s.all { it.isDigit() }) return null // numbers and short codes do not tell the service
        return all.firstOrNull { svc -> svc.smsSenders.any { alnum(it) == s } }
            ?: all.firstOrNull { svc ->
                svc.smsSenders.any {
                    val n = alnum(it)
                    n.length >= 4 && (s.startsWith(n) || (n.startsWith(s) && s.length >= 4))
                }
            }
    }

    /** One compiled pattern per service keyword, in list order; built on the first [byText] (an SMS without a sender name). */
    private val keywordPatterns: List<Pair<Service, Regex>> by lazy {
        all.flatMap { svc -> svc.keywords.map { k -> svc to Regex("(^|[^a-z0-9])${Regex.escape(k)}([^a-z0-9]|$)", RegexOption.IGNORE_CASE) } }
    }

    /** Looks for the service name in the text ("G-123456 ist dein Google-Bestätigungscode"); the earliest match wins. */
    fun byText(text: String?): Service? {
        val t = text.orEmpty().lowercase()
        var best: Service? = null
        var bestIdx = Int.MAX_VALUE
        for ((svc, re) in keywordPatterns) {
            val m = re.find(t) ?: continue
            if (m.range.first < bestIdx) {
                best = svc
                bestIdx = m.range.first
            }
        }
        return best
    }

    /** SMS: sender name first, then the service named in the text; a WebOTP line beats both. */
    fun resolveSms(from: String?, text: String?, originDomain: String?): Origin {
        if (originDomain != null) return resolveOriginDomain(originDomain)
        val svc = bySmsSender(from) ?: byText(text)
        return Origin(svc, svc?.domains.orEmpty())
    }

    /** Mail: only the real sender domain counts, never the text (except a WebOTP line). */
    fun resolveMail(from: String?, originDomain: String?): Origin {
        if (originDomain != null) return resolveOriginDomain(originDomain)
        val addr = from.orEmpty().lowercase()
        val fromHost = if ('@' in addr) addr.substringAfterLast('@') else addr
        val fromDomain = Domains.registrable(fromHost)
        if (fromDomain == null || fromDomain in GENERIC_MAILERS) return Origin(null, emptyList())
        val svc = byDomain(fromHost)
        if (svc != null) return Origin(svc, (svc.domains + fromDomain).distinct())
        return Origin(null, listOf(fromDomain))
    }

    private fun resolveOriginDomain(originDomain: String): Origin {
        val d = Domains.registrable(originDomain)
        val svc = byDomain(d)
        return Origin(svc, (listOfNotNull(d) + svc?.domains.orEmpty()).distinct())
    }

    companion object {
        /** Banks and payment services, same list as companion/src/services.js (an explicit noAuto in the JSON wins). */
        val FINANCE = setOf(
            "paypal", "sparkasse", "vrbank", "ing", "dkb", "comdirect", "commerzbank", "deutschebank", "n26",
            "revolut", "trade-republic", "klarna", "binance", "coinbase", "stripe",
        )

        /** Freemailers and bulk-mail services say nothing about the site a code is for. */
        val GENERIC_MAILERS = setOf(
            "gmail.com", "googlemail.com", "outlook.com", "hotmail.com", "live.com", "yahoo.com", "gmx.de", "gmx.net", "web.de",
            "icloud.com", "sendgrid.net", "amazonses.com", "mailgun.org", "mandrillapp.com", "sparkpostmail.com", "mailchimp.com",
            "mcsv.net", "postmarkapp.com", "sendinblue.com", "brevo.com", "mailjet.com", "zendesk.com", "freshdesk.com",
        )

        private fun alnum(s: String) = s.lowercase().filter { it in 'a'..'z' || it in '0'..'9' }

        /** Parses services.json (an array of service objects). */
        fun parse(json: String): Services {
            val arr = JSONArray(json)
            fun strings(a: JSONArray?): List<String>? = a?.let { x -> (0 until x.length()).map { x.getString(it) } }
            val list = (0 until arr.length()).map { i ->
                val o = arr.getJSONObject(i)
                val id = o.getString("id")
                val name = o.optString("name", id)
                Service(
                    id = id,
                    name = name,
                    domains = strings(o.optJSONArray("domains")).orEmpty().map { it.lowercase() },
                    mailDomains = strings(o.optJSONArray("mailDomains")).orEmpty().map { it.lowercase() },
                    smsSenders = (strings(o.optJSONArray("smsSenders")) ?: listOf(name)).map { it.lowercase() },
                    keywords = (strings(o.optJSONArray("keywords")) ?: listOf(name)).map { it.lowercase() },
                    finance = when {
                        o.has("noAuto") -> o.optBoolean("noAuto")
                        o.has("finance") -> o.optBoolean("finance")
                        else -> id in FINANCE
                    },
                )
            }
            return Services(list)
        }

        @Volatile private var cached: Services? = null

        /** The service list from the assets (generated from companion/src/services.json at build time). */
        fun load(ctx: Context): Services = cached ?: synchronized(this) {
            cached ?: parse(ctx.applicationContext.assets.open("services.json").bufferedReader().use { it.readText() })
                .also { cached = it }
        }
    }
}

/** Registrable domain (eTLD+1) without a public-suffix library; same approach as extension/lib/pipeline.js. */
object Domains {
    /** Two-level public suffixes (an excerpt of the Public Suffix List), enough for sender and site domains. */
    private val TWO_LEVEL = setOf(
        "co.uk", "org.uk", "ac.uk", "gov.uk", "me.uk", "ltd.uk", "plc.uk", "net.uk",
        "com.au", "net.au", "org.au", "edu.au", "gov.au",
        "co.jp", "ne.jp", "or.jp", "ac.jp", "go.jp",
        "com.br", "net.br", "org.br", "gov.br",
        "co.at", "or.at", "gv.at", "ac.at",
        "co.nz", "org.nz", "net.nz", "co.za", "org.za", "co.in", "net.in", "org.in", "firm.in",
        "com.mx", "com.ar", "com.tr", "com.cn", "com.hk", "com.sg", "com.tw", "co.kr", "or.kr",
        "co.il", "com.pl", "com.es", "com.pt", "co.id", "com.my", "com.ph", "com.vn", "co.th",
        // Common private suffixes under which anyone can have their own site
        "github.io", "gitlab.io", "pages.dev", "netlify.app", "vercel.app", "web.app", "firebaseapp.com",
        "herokuapp.com", "azurewebsites.net", "cloudfront.net", "blogspot.com", "workers.dev",
    )

    internal fun clean(host: String) = host.lowercase().trim().substringAfterLast('@').trim('.')

    fun registrable(hostOrDomain: String?): String? {
        if (hostOrDomain.isNullOrBlank()) return null
        val h = clean(hostOrDomain)
        if (h.isEmpty() || '.' !in h || h.all { it.isDigit() || it == '.' } || ':' in h) return null
        val parts = h.split('.')
        if (parts.any { it.isEmpty() }) return null
        if (parts.size >= 3 && parts.takeLast(2).joinToString(".") in TWO_LEVEL) return parts.takeLast(3).joinToString(".")
        if (parts.size == 2 && h in TWO_LEVEL) return null // a bare public suffix is nobody's domain
        return parts.takeLast(2).joinToString(".")
    }
}
