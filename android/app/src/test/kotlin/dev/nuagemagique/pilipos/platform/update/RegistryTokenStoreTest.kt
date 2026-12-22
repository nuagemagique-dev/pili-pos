package dev.nuagemagique.pilipos.platform.update

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.security.KeyStoreException
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey

class RegistryTokenStoreTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val key = newKey()
    private val dir get() = File(tmp.root, "platform")
    private val sealed get() = File(dir, RegistryTokenStore.FILE_NAME)

    private fun newKey(): SecretKey = KeyGenerator.getInstance("AES").apply { init(256) }.generateKey()

    private fun store(
        dropFile: File? = null,
        key: () -> SecretKey = { this.key },
    ) = RegistryTokenStore(dir, dropFile, key)

    @Test
    fun aTokenIsReadBackByAnotherInstanceAndNeverWrittenInClear() {
        assertNull(store().read())
        assertTrue(store().write("  $TOKEN\n"))
        assertEquals(TOKEN, store().read())
        assertFalse(String(sealed.readBytes(), Charsets.ISO_8859_1).contains(TOKEN))
    }

    @Test
    fun aNewTokenReplacesTheOldOneAndClearForgetsIt() {
        val store = store()
        store.write(TOKEN)
        store.write(TOKEN.reversed())
        assertEquals(TOKEN.reversed(), store.read())
        store.clear()
        assertNull(store.read())
    }

    @Test
    fun whatDoesNotLookLikeATokenIsRefusedAndTheOldOneStays() {
        val store = store()
        store.write(TOKEN)
        listOf("", "short", "with space $TOKEN", "a".repeat(RegistryTokenStore.MAX_LENGTH + 1), "é".repeat(30)).forEach {
            assertFalse(it, store.write(it))
        }
        assertEquals(TOKEN, store.read())
    }

    @Test
    fun aFileOfAnotherKeyOrADamagedOneGivesNoToken() {
        store().write(TOKEN)
        assertNull(store(key = ::newKey).read())
        sealed.writeBytes(ByteArray(3))
        assertNull(store().read())
    }

    @Test
    fun aKeystoreThatFailsStoresNothingAndDoesNotThrow() {
        val broken = store(key = { throw KeyStoreException("no key") })
        assertFalse(broken.write(TOKEN))
        assertFalse(sealed.exists())
    }

    @Test
    fun aDroppedFileIsTakenInAndDeleted() {
        val drop = File(tmp.root, "registry-token.txt").apply { writeText("$TOKEN\n") }
        assertEquals(TOKEN, store(drop).read())
        assertFalse(drop.exists())
        assertEquals(TOKEN, store(drop).read())
    }

    @Test
    fun aDroppedFileThatIsNoTokenIsDeletedToo() {
        val drop = File(tmp.root, "registry-token.txt").apply { writeText("not a token") }
        assertNull(store(drop).read())
        assertFalse(drop.exists())
    }

    private companion object {
        /** Not a real token: the shape is all that counts here. */
        const val TOKEN = "test_0123456789abcdefghijABCDEFGHIJ"
    }
}
