package click.henrik.codeautofill

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.io.File
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Speichert die Anmeldedaten (AppAuth-AuthState als JSON) verschlüsselt im App-eigenen Speicher.
 * Der AES-256-GCM-Schlüssel liegt im Android-Keystore und verlässt das Gerät nie.
 */
class TokenStore(ctx: Context) {
    private val dir = File(ctx.applicationContext.filesDir, "accounts").apply { mkdirs() }

    /** Handle to the Keystore key (the key material stays in the Keystore); looked up once per process. */
    private var key: SecretKey? = null

    private fun key(): SecretKey = key ?: lookUpKey().also { key = it }

    private fun lookUpKey(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getEntry(ALIAS, null) as? KeyStore.SecretKeyEntry)?.let { return it.secretKey }
        val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        gen.init(
            KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build(),
        )
        return gen.generateKey()
    }

    @Synchronized
    fun save(name: String, plain: String) {
        val c = Cipher.getInstance(TRANSFORM)
        c.init(Cipher.ENCRYPT_MODE, key())
        val enc = c.doFinal(plain.toByteArray(Charsets.UTF_8))
        val data = Base64.encodeToString(c.iv, Base64.NO_WRAP) + ":" + Base64.encodeToString(enc, Base64.NO_WRAP)
        val tmp = File(dir, "$name.tmp")
        tmp.writeText(data)
        tmp.renameTo(File(dir, "$name.bin"))
    }

    @Synchronized
    fun load(name: String): String? {
        val f = File(dir, "$name.bin")
        if (!f.exists()) return null
        return try {
            val (iv, enc) = f.readText().split(":", limit = 2)
            val c = Cipher.getInstance(TRANSFORM)
            c.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, Base64.decode(iv, Base64.NO_WRAP)))
            String(c.doFinal(Base64.decode(enc, Base64.NO_WRAP)), Charsets.UTF_8)
        } catch (e: Exception) {
            null // z. B. nach Wiederherstellung auf einem anderen Gerät: neu anmelden
        }
    }

    @Synchronized
    fun delete(name: String) {
        File(dir, "$name.bin").delete()
    }

    private companion object {
        const val ALIAS = "code-autofill-tokens"
        const val TRANSFORM = "AES/GCM/NoPadding"
    }
}
