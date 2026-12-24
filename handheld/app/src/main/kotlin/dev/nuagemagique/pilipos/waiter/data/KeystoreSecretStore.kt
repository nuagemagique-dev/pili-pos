package dev.nuagemagique.pilipos.waiter.data

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import dev.nuagemagique.pilipos.waiter.core.SecretException
import dev.nuagemagique.pilipos.waiter.core.SecretStore
import java.io.IOException
import java.security.GeneralSecurityException
import java.security.KeyStore
import java.security.ProviderException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import javax.inject.Inject

/** Seals the device token with an AES key that never leaves the Android Keystore. */
class KeystoreSecretStore
    @Inject
    constructor() : SecretStore {
        override fun seal(plain: ByteArray): ByteArray =
            guarded {
                val cipher = Cipher.getInstance(TRANSFORMATION)
                cipher.init(Cipher.ENCRYPT_MODE, existingKey() ?: newKey())
                cipher.iv + cipher.doFinal(plain)
            }

        override fun open(sealed: ByteArray): ByteArray =
            guarded {
                val key = existingKey() ?: throw GeneralSecurityException("no key")
                val cipher = Cipher.getInstance(TRANSFORMATION)
                cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(TAG_BITS, sealed, 0, IV_BYTES))
                cipher.doFinal(sealed, IV_BYTES, sealed.size - IV_BYTES)
            }

        private fun existingKey(): SecretKey? = KeyStore.getInstance(PROVIDER).apply { load(null) }.getKey(ALIAS, null) as SecretKey?

        private fun newKey(): SecretKey {
            val spec =
                KeyGenParameterSpec
                    .Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .setKeySize(KEY_BITS)
                    .build()
            return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, PROVIDER).apply { init(spec) }.generateKey()
        }

        /** Every failure reaches the core as a `SecretException`; only the kind of failure is told, never the data. */
        private fun <T> guarded(work: () -> T): T =
            try {
                work()
            } catch (e: GeneralSecurityException) {
                throw failed(e)
            } catch (e: ProviderException) {
                throw failed(e)
            } catch (e: IOException) {
                throw failed(e)
            } catch (e: IllegalArgumentException) {
                throw failed(e)
            }

        private fun failed(cause: Exception): SecretException =
            SecretException.Failed(cause.javaClass.simpleName).apply { initCause(cause) }

        private companion object {
            const val PROVIDER = "AndroidKeyStore"
            const val ALIAS = "pili_waiter_device"
            const val TRANSFORMATION = "AES/GCM/NoPadding"
            const val KEY_BITS = 256
            const val TAG_BITS = 128
            const val IV_BYTES = 12
        }
    }
