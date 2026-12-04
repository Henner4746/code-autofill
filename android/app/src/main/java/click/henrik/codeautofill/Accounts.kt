package click.henrik.codeautofill

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import click.henrik.codeautofill.core.MailProvider
import net.openid.appauth.AuthState
import net.openid.appauth.AuthorizationException
import net.openid.appauth.AuthorizationRequest
import net.openid.appauth.AuthorizationResponse
import net.openid.appauth.AuthorizationService
import net.openid.appauth.AuthorizationServiceConfiguration
import net.openid.appauth.ResponseTypeValues
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/** The two mail providers the user signs in to directly in the app. */
enum class Provider(val id: String, val label: String) {
    GOOGLE("google", "Google"),
    MICROSOFT("microsoft", "Microsoft");

    fun clientId(ctx: Context): String {
        val override = Prefs(ctx).clientIdOverride(this)
        if (override.isNotEmpty()) return override
        return if (this == GOOGLE) Config.GOOGLE_CLIENT_ID else Config.MICROSOFT_CLIENT_ID
    }

    val redirect: Uri get() = Uri.parse(if (this == GOOGLE) Config.GOOGLE_REDIRECT else Config.MICROSOFT_REDIRECT)

    val serviceConfig: AuthorizationServiceConfiguration
        get() = if (this == GOOGLE) {
            AuthorizationServiceConfiguration(Uri.parse(Config.GOOGLE_AUTH), Uri.parse(Config.GOOGLE_TOKEN))
        } else {
            AuthorizationServiceConfiguration(Uri.parse(Config.MICROSOFT_AUTH), Uri.parse(Config.MICROSOFT_TOKEN))
        }

    val scopes: String get() = if (this == GOOGLE) Config.GOOGLE_SCOPES else Config.MICROSOFT_SCOPES
    val requestCode: Int get() = 4100 + ordinal

    /** The same provider as the native library names it. */
    val core: MailProvider get() = if (this == GOOGLE) MailProvider.GOOGLE else MailProvider.MICROSOFT

    companion object {
        fun of(p: MailProvider): Provider = if (p == MailProvider.GOOGLE) GOOGLE else MICROSOFT
    }
}

/**
 * Sign-in with OAuth 2.0 (authorization code + PKCE) in the browser through AppAuth.
 * The app only gets read access to mail; it never sees passwords.
 *
 * All reads and writes of the stored sign-in go through [AuthPersist], which keeps sign-out final while a
 * background poll is still running and writes only when something changed.
 */
object Accounts {
    private const val GOOGLE_REVOKE = "https://oauth2.googleapis.com/revoke"

    @Volatile private var persistInstance: AuthPersist? = null

    fun persist(ctx: Context): AuthPersist = persistInstance ?: synchronized(this) {
        persistInstance ?: AuthPersist(DeviceAuthStore(ctx.applicationContext)).also { persistInstance = it }
    }

    fun isConfigured(ctx: Context, p: Provider) = p.clientId(ctx).isNotEmpty()

    private fun parse(json: String?): AuthState? = json?.let { runCatching { AuthState.jsonDeserialize(it) }.getOrNull() }

    /**
     * What the screen and the mail loop ask about an account (signed in, e-mail), parsed once per stored JSON.
     * The main screen asks on every refresh and the mail loop every few seconds; [AuthPersist] hands out the same
     * String until the sign-in changes, so an identity check is enough to know the parse is still current.
     */
    private class Info(val json: String?) {
        private val state = parse(json)
        val signedIn = state?.refreshToken != null
        val email: String? by lazy {
            val claims = state?.parsedIdToken?.additionalClaims
            (claims?.get("email") ?: claims?.get("preferred_username"))?.toString()
        }
    }

    private val infos = arrayOfNulls<Info>(Provider.entries.size)

    private fun info(ctx: Context, p: Provider): Info {
        val json = persist(ctx).json(p.id)
        infos[p.ordinal]?.takeIf { it.json === json }?.let { return it }
        return Info(json).also { infos[p.ordinal] = it }
    }

    /** An account is stored for this provider (it may still need a new sign-in, see [needsReauth]). */
    fun isSignedIn(ctx: Context, p: Provider) = info(ctx, p).signedIn

    /** The sign-in expired or was revoked; mail of this account is not polled until the user signs in again. */
    fun needsReauth(ctx: Context, p: Provider) = isSignedIn(ctx, p) && persist(ctx).needsReauth(p.id)

    /** Signed in and usable: this account's mail is polled. */
    fun isActive(ctx: Context, p: Provider) = isSignedIn(ctx, p) && !persist(ctx).needsReauth(p.id)

    fun generation(ctx: Context, p: Provider): Long = persist(ctx).generation(p.id)

    fun email(ctx: Context, p: Provider): String? = info(ctx, p).email

    fun anySignedIn(ctx: Context) = Provider.entries.any { isSignedIn(ctx, it) }

    fun anyActive(ctx: Context) = Provider.entries.any { isActive(ctx, it) }

    /** Starts the sign-in in the browser; the result arrives in [handleResult]. */
    @Suppress("DEPRECATION")
    fun signIn(activity: Activity, p: Provider) {
        val req = AuthorizationRequest.Builder(p.serviceConfig, p.clientId(activity), ResponseTypeValues.CODE, p.redirect)
            .setScope(p.scopes)
            .setPrompt(if (p == Provider.GOOGLE) "consent" else "select_account")
            .build()
        val service = AuthorizationService(activity)
        activity.startActivityForResult(service.getAuthorizationRequestIntent(req), p.requestCode)
    }

    /**
     * Handles the return from the browser and exchanges the code for tokens. [done] gets null on success, otherwise
     * an error text.
     */
    fun handleResult(activity: Activity, requestCode: Int, data: Intent?, done: (Provider, String?) -> Unit): Boolean {
        val p = Provider.entries.firstOrNull { it.requestCode == requestCode } ?: return false
        if (data == null) {
            done(p, activity.getString(R.string.signin_cancelled))
            return true
        }
        val resp = AuthorizationResponse.fromIntent(data)
        val ex = AuthorizationException.fromIntent(data)
        if (resp == null) {
            done(p, ex?.errorDescription ?: ex?.error ?: activity.getString(R.string.signin_cancelled))
            return true
        }
        val st = AuthState(resp, ex)
        val service = AuthorizationService(activity)
        service.performTokenRequest(resp.createTokenExchangeRequest()) { tokenResp, tokenEx ->
            st.update(tokenResp, tokenEx)
            service.dispose()
            if (tokenResp != null && st.refreshToken != null) {
                // A new sign-in starts a new generation: a poll of the previous sign-in can no longer write.
                // Storing it can fail (storage full, Keystore error): reported like a failed sign-in, not a crash.
                val stored = runCatching { persist(activity).signIn(p.id, st.jsonSerializeString()) }
                stored.exceptionOrNull()?.let {
                    done(p, it.message ?: it.javaClass.simpleName)
                    return@performTokenRequest
                }
                Prefs(activity).resetMailState(p)
                Notifier.cancelReauth(activity, p)
                done(p, null)
            } else {
                done(p, tokenEx?.errorDescription ?: tokenEx?.error ?: "token")
            }
        }
        return true
    }

    /**
     * Deletes the account on this device right away and, for Google, revokes its tokens (best effort, in the
     * background). A poll that is still running cannot bring the account back (see [AuthPersist]).
     */
    fun signOut(ctx: Context, p: Provider) {
        val old = parse(persist(ctx).signOut(p.id))
        Prefs(ctx).resetMailState(p)
        Notifier.cancelReauth(ctx, p)
        when (p) {
            Provider.GOOGLE -> {
                // Revoking the refresh token ends the whole grant, including access tokens issued from it
                val token = old?.refreshToken ?: old?.accessToken
                if (token != null) thread(name = "revoke") { runCatching { revokeGoogle(token) } }
            }
            // Personal Microsoft accounts (the "consumers" tenant) offer no token revocation endpoint. Deleting the
            // refresh token here means this app can no longer use it; the grant itself is removed by the user at
            // account.live.com/consent/Manage, which the app points to after sign-out.
            Provider.MICROSOFT -> Unit
        }
    }

    /** https://developers.google.com/identity/protocols/oauth2/native-app#tokenrevoke (token in the body, not the URL). */
    private fun revokeGoogle(token: String) {
        val c = URL(GOOGLE_REVOKE).openConnection() as HttpURLConnection
        try {
            c.connectTimeout = 10_000
            c.readTimeout = 10_000
            c.requestMethod = "POST"
            c.doOutput = true
            c.setRequestProperty("Content-Type", "application/x-www-form-urlencoded")
            c.outputStream.use { it.write("token=${URLEncoder.encode(token, "UTF-8")}".toByteArray(Charsets.UTF_8)) }
            c.responseCode // 200 revoked, 400 already invalid: either way there is nothing left to do
        } finally {
            c.disconnect()
        }
    }

    /**
     * Returns a valid access token (refreshing it if needed). Call from background threads only.
     * [forceRefresh] fetches a new access token even if the stored one has not expired yet (used once after a 401).
     * The state is written back only if it changed and the account was not signed out meanwhile.
     * Throws [ReauthRequired] when the user has to sign in again.
     */
    fun accessToken(ctx: Context, p: Provider, service: AuthorizationService, forceRefresh: Boolean = false): String {
        val persist = persist(ctx)
        val snap = persist.read(p.id)
        val st = parse(snap.json)?.takeIf { it.refreshToken != null } ?: throw ReauthRequired(p, snap.generation)
        val before = st.jsonSerializeString()
        if (forceRefresh) st.needsTokenRefresh = true
        val latch = CountDownLatch(1)
        var token: String? = null
        var error: AuthorizationException? = null
        st.performActionWithFreshTokens(service) { t, _, e ->
            token = t
            error = e
            latch.countDown()
        }
        if (!latch.await(30, TimeUnit.SECONDS)) throw IllegalStateException("timeout")
        // Renewed tokens (also a rotated refresh token) are saved right away
        persist.saveIfChanged(p.id, snap.generation, before, st.jsonSerializeString())
        error?.let {
            // invalid_grant and the like: the refresh token was revoked or expired, only a new sign-in helps
            if (it.type == AuthorizationException.TYPE_OAUTH_TOKEN_ERROR) throw ReauthRequired(p, snap.generation)
            throw IllegalStateException(it.errorDescription ?: it.error ?: "auth")
        }
        return token ?: throw ReauthRequired(p, snap.generation)
    }

    /** @param generation the account generation the failing poll started with (see [AuthPersist.markNeedsReauth]) */
    class ReauthRequired(val provider: Provider, val generation: Long) : Exception("reauth ${provider.id}")
}

/** [AuthPersist.Store] on the device: tokens encrypted in [TokenStore], the "sign in again" flag in [Prefs]. */
private class DeviceAuthStore(ctx: Context) : AuthPersist.Store {
    private val tokens = TokenStore(ctx)
    private val prefs = Prefs(ctx)

    override fun load(name: String) = tokens.load(name)
    override fun save(name: String, json: String) = tokens.save(name, json)
    override fun delete(name: String) = tokens.delete(name)
    override fun needsReauth(name: String) = prefs.needsReauth(name)
    override fun setNeedsReauth(name: String, value: Boolean) = prefs.setNeedsReauth(name, value)
}
