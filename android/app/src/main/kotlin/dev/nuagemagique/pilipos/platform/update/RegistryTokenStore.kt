package dev.nuagemagique.pilipos.platform.update

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import timber.log.Timber
import java.io.File
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * The read-only registry token of this till (a GitHub token that can only read packages), entered on the till and
 * never part of an APK or of a backup. The file [FILE_NAME] holds it encrypted (AES-GCM) with a key of the Android
 * Keystore that never leaves the device; the token itself is never logged nor written to the audit log.
 *
 * [dropFile] (debug builds only) is a plain file a technician puts there over adb: it is taken in at the next read
 * and deleted. Blocking: call it off the main thread.
 */
class RegistryTokenStore(
    private val dir: File,
    private val dropFile: File? = null,
    private val key: () -> SecretKey = ::keystoreKey,
) {
    private val file get() = File(dir, FILE_NAME)

    /** The token, or null when none is stored or it cannot be decrypted. */
    @Synchronized
    fun read(): String? {
        importDropped()
        if (!file.isFile) return null
        return guarded("read") {
            val bytes = file.readBytes()
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(TAG_BITS, bytes, 0, IV_BYTES))
            String(cipher.doFinal(bytes, IV_BYTES, bytes.size - IV_BYTES), Charsets.UTF_8)
        }
    }

    /** Stores [token] in place of the previous one; false when it does not look like a token or was not written. */
    @Synchronized
    fun write(token: String): Boolean {
        val value = token.trim()
        if (!looksValid(value)) return false
        return guarded("write") {
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.ENCRYPT_MODE, key())
            val sealed = cipher.iv + cipher.doFinal(value.toByteArray(Charsets.UTF_8))
            dir.mkdirs()
            val partial = File(dir, "$FILE_NAME.part")
            partial.writeBytes(sealed)
            Files.move(partial.toPath(), file.toPath(), StandardCopyOption.REPLACE_EXISTING)
            true
        } ?: false
    }

    /** Forgets the token. */
    @Synchronized
    fun clear() {
        file.delete()
    }

    private fun importDropped() {
        val dropped = dropFile?.takeIf { it.isFile } ?: return
        val stored = guarded("import") { write(dropped.readText(Charsets.UTF_8)) } ?: false
        dropped.delete()
        Timber.i("RegistryTokenStore: dropped file taken in, stored=%s", stored)
    }

    private fun <T> guarded(
        what: String,
        block: () -> T,
    ): T? =
        try {
            block()
        } catch (
            @Suppress("TooGenericExceptionCaught") e: Exception,
        ) {
            // The class name only: a message could quote what was being read.
            Timber.w("RegistryTokenStore: %s failed (%s)", what, e.javaClass.simpleName)
            null
        }

    companion object {
        /** The encrypted token, in `filesDir/platform`. */
        const val FILE_NAME = "registry-token.bin"

        /** The debug drop file, relative to `filesDir`. */
        const val DROP_PATH = "platform/registry-token.txt"

        /** The longest token accepted. */
        const val MAX_LENGTH = 255

        private const val MIN_LENGTH = 20
        private const val TRANSFORMATION = "AES/GCM/NoPadding"
        private const val TAG_BITS = 128
        private const val IV_BYTES = 12
        private const val KEYSTORE = "AndroidKeyStore"
        private const val ALIAS = "pili-registry-token"
        private const val KEY_BITS = 256
        private val SHAPE = Regex("^[A-Za-z0-9_]{$MIN_LENGTH,$MAX_LENGTH}$")

        /** True when [token] has the shape of a GitHub token (letters, digits, underscore). */
        fun looksValid(token: String): Boolean = SHAPE.matches(token.trim())

        private fun keystoreKey(): SecretKey {
            val store = KeyStore.getInstance(KEYSTORE).apply { load(null) }
            (store.getKey(ALIAS, null) as? SecretKey)?.let { return it }
            val purposes = KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
            val spec =
                KeyGenParameterSpec
                    .Builder(ALIAS, purposes)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .setKeySize(KEY_BITS)
                    .build()
            return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE).run {
                init(spec)
                generateKey()
            }
        }
    }
}
