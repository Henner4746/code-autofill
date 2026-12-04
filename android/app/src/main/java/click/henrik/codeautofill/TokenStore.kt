package click.henrik.codeautofill

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.io.File
import java.io.FileOutputStream
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Stores the sign-ins (the AppAuth AuthState as JSON) encrypted in the app's private storage.
 * The AES-256-GCM key lives in the Android Keystore and never leaves the device.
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
        replaceFile(File(dir, "$name.bin"), File(dir, "$name.tmp"), data.toByteArray(Charsets.UTF_8))
    }

    @Synchronized
    fun load(name: String): String? =
        // A .tmp file is left only by a crash during a save ([replaceFile] writes it completely before touching .bin).
        // .bin is read first; the .tmp copy matters only when .bin is unreadable, i.e. the in-place fallback was cut off.
        decrypt(File(dir, "$name.bin")) ?: decrypt(File(dir, "$name.tmp"))

    private fun decrypt(f: File): String? {
        if (!f.exists()) return null
        return try {
            val (iv, enc) = f.readText().split(":", limit = 2)
            val c = Cipher.getInstance(TRANSFORM)
            c.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, Base64.decode(iv, Base64.NO_WRAP)))
            String(c.doFinal(Base64.decode(enc, Base64.NO_WRAP)), Charsets.UTF_8)
        } catch (e: Exception) {
            null // e.g. after a restore on another device (the Keystore key is not there): sign in again
        }
    }

    @Synchronized
    fun delete(name: String) {
        File(dir, "$name.bin").delete()
        File(dir, "$name.tmp").delete()
    }

    private companion object {
        const val ALIAS = "code-autofill-tokens"
        const val TRANSFORM = "AES/GCM/NoPadding"
    }
}

/**
 * Replaces [target] with [bytes]: written to [tmp] and synced first, then renamed over [target], so a crash leaves
 * either the old or the new file. Should the rename fail, [target] is overwritten in place rather than left as it
 * was: the caller keeps the new value in memory, and an old sign-in on disk (with a refresh token that may have
 * been rotated since) would only show up after the next restart. Throws if neither works.
 */
internal fun replaceFile(target: File, tmp: File, bytes: ByteArray, rename: (File, File) -> Boolean = File::renameTo) {
    writeSynced(tmp, bytes)
    if (rename(tmp, target)) return
    writeSynced(target, bytes)
    tmp.delete()
}

private fun writeSynced(f: File, bytes: ByteArray) {
    FileOutputStream(f).use {
        it.write(bytes)
        it.fd.sync()
    }
}
