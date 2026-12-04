package click.henrik.codeautofill

/**
 * Öffentliche OAuth-Client-IDs (keine Geheimnisse – bei Apps ohne Server sind sie per Definition öffentlich).
 * Leer = noch nicht eingerichtet; die Anmelde-Knöpfe weisen dann darauf hin.
 * Eigene IDs (z. B. ein persönliches Google-Projekt ohne Warnhinweis) lassen sich in der App unter
 * "Erweitert" eintragen und haben Vorrang.
 */
object Config {
    // Google Cloud project "Codehop" (mail-sorter-501915), Android client bound to the release key, custom URI scheme enabled
    const val GOOGLE_CLIENT_ID = "138485231941-aojgs5mor43f09j1ot2ctdor6jgjbb9c.apps.googleusercontent.com"
    // Entra app registration "Codehop" (personal Microsoft accounts only, Mail.Read delegated)
    const val MICROSOFT_CLIENT_ID = "503a5aa6-0d2d-43f5-a77a-74fdbd074b6b"

    const val GOOGLE_REDIRECT = "click.henrik.codeautofill:/oauth2redirect"
    const val MICROSOFT_REDIRECT = "click.henrik.codeautofill://auth"

    const val GOOGLE_AUTH = "https://accounts.google.com/o/oauth2/v2/auth"
    const val GOOGLE_TOKEN = "https://oauth2.googleapis.com/token"
    const val GOOGLE_SCOPES = "openid email https://www.googleapis.com/auth/gmail.readonly"

    const val MICROSOFT_AUTH = "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize"
    const val MICROSOFT_TOKEN = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token"
    const val MICROSOFT_SCOPES = "openid email offline_access https://graph.microsoft.com/Mail.Read"
}
