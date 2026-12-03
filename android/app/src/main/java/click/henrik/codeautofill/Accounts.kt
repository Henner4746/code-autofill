package click.henrik.codeautofill

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import net.openid.appauth.AuthState
import net.openid.appauth.AuthorizationException
import net.openid.appauth.AuthorizationRequest
import net.openid.appauth.AuthorizationResponse
import net.openid.appauth.AuthorizationService
import net.openid.appauth.AuthorizationServiceConfiguration
import net.openid.appauth.ResponseTypeValues
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/** Die beiden Mail-Anbieter, bei denen man sich direkt in der App anmeldet. */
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
}

/**
 * Anmeldung per OAuth 2.0 (Autorisierungscode + PKCE) im Browser über AppAuth.
 * Die App bekommt nur Lesezugriff auf Mails; Passwörter sieht sie nie.
 */
object Accounts {
    fun isConfigured(ctx: Context, p: Provider) = p.clientId(ctx).isNotEmpty()

    fun state(ctx: Context, p: Provider): AuthState? =
        TokenStore(ctx).load(p.id)?.let { runCatching { AuthState.jsonDeserialize(it) }.getOrNull() }

    fun isSignedIn(ctx: Context, p: Provider) = state(ctx, p)?.refreshToken != null

    fun email(ctx: Context, p: Provider): String? {
        val claims = state(ctx, p)?.parsedIdToken?.additionalClaims ?: return null
        return (claims["email"] ?: claims["preferred_username"])?.toString()
    }

    fun anySignedIn(ctx: Context) = Provider.entries.any { isSignedIn(ctx, it) }

    /** Startet die Anmeldung im Browser; das Ergebnis kommt in [handleResult] an. */
    @Suppress("DEPRECATION")
    fun signIn(activity: Activity, p: Provider) {
        val req = AuthorizationRequest.Builder(p.serviceConfig, p.clientId(activity), ResponseTypeValues.CODE, p.redirect)
            .setScope(p.scopes)
            .setPrompt(if (p == Provider.GOOGLE) "consent" else "select_account")
            .build()
        val service = AuthorizationService(activity)
        activity.startActivityForResult(service.getAuthorizationRequestIntent(req), p.requestCode)
    }

    /** Wertet die Rückkehr aus dem Browser aus und tauscht den Code gegen Tokens. */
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
                TokenStore(activity).save(p.id, st.jsonSerializeString())
                done(p, null)
            } else {
                done(p, tokenEx?.errorDescription ?: tokenEx?.error ?: "token")
            }
        }
        return true
    }

    fun signOut(ctx: Context, p: Provider) {
        TokenStore(ctx).delete(p.id)
        Prefs(ctx).setMailCursor(p, 0)
    }

    /**
     * Liefert ein gültiges Zugriffstoken (erneuert es bei Bedarf). Nur aus Hintergrund-Threads aufrufen.
     * Wirft [ReauthRequired], wenn der Nutzer sich neu anmelden muss.
     */
    fun accessToken(ctx: Context, p: Provider): String {
        val st = state(ctx, p) ?: throw ReauthRequired(p)
        val service = AuthorizationService(ctx.applicationContext)
        try {
            val latch = CountDownLatch(1)
            var token: String? = null
            var error: AuthorizationException? = null
            st.performActionWithFreshTokens(service) { t, _, e ->
                token = t
                error = e
                latch.countDown()
            }
            if (!latch.await(30, TimeUnit.SECONDS)) throw IllegalStateException("timeout")
            // Erneuerte Tokens (auch neue Refresh-Tokens) sofort sichern
            TokenStore(ctx).save(p.id, st.jsonSerializeString())
            error?.let {
                if (it.type == AuthorizationException.TYPE_OAUTH_TOKEN_ERROR) throw ReauthRequired(p)
                throw IllegalStateException(it.errorDescription ?: it.error ?: "auth")
            }
            return token ?: throw ReauthRequired(p)
        } finally {
            service.dispose()
        }
    }

    class ReauthRequired(val provider: Provider) : Exception("reauth ${provider.id}")
}
