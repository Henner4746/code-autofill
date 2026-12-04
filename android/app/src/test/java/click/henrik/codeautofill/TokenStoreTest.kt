package click.henrik.codeautofill

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertFalse
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** The file handling of [TokenStore.save] (the encryption needs the Android Keystore and is not covered here). */
class TokenStoreTest {
    @get:Rule val folder = TemporaryFolder()

    @Test
    fun replacesTheFileThroughTheTemporaryOne() {
        val target = folder.newFile("google.bin").apply { writeText("old") }
        val tmp = java.io.File(folder.root, "google.tmp")
        replaceFile(target, tmp, "new".toByteArray())
        assertArrayEquals("new".toByteArray(), target.readBytes())
        assertFalse(tmp.exists())
    }

    @Test
    fun failedRenameStillReplacesTheOldValue() {
        val target = folder.newFile("google.bin").apply { writeText("old") }
        val tmp = java.io.File(folder.root, "google.tmp")
        replaceFile(target, tmp, "new".toByteArray(), rename = { _, _ -> false })
        assertArrayEquals("new".toByteArray(), target.readBytes())
        assertFalse("no leftover", tmp.exists())
    }
}
