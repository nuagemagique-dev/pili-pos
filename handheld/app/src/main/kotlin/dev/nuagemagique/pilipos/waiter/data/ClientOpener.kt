package dev.nuagemagique.pilipos.waiter.data

import android.annotation.SuppressLint
import android.content.Context
import android.os.Build
import dagger.hilt.android.qualifiers.ApplicationContext
import dev.nuagemagique.pilipos.waiter.BuildConfig
import dev.nuagemagique.pilipos.waiter.core.DeviceInfo
import dev.nuagemagique.pilipos.waiter.core.HandheldClient
import dev.nuagemagique.pilipos.waiter.core.HandheldClientInterface
import timber.log.Timber
import java.io.File
import javax.inject.Inject

/** Opens the client core. Tests give their own. */
interface ClientOpener {
    /** The serial number Android gives to this app, null when the manager has to type it. */
    val serial: String?

    /** Blocks on the disk and the key store: never on the main thread. Throws `HandheldException`. */
    fun open(): HandheldClientInterface
}

/** The core of this process, with its files in the private storage of the app. */
class RealClientOpener
    @Inject
    constructor(
        @param:ApplicationContext private val context: Context,
        private val secrets: KeystoreSecretStore,
    ) : ClientOpener {
        override val serial: String? by lazy { deviceSerial() }

        override fun open(): HandheldClientInterface {
            val dir = File(context.filesDir, "waiter")
            if (!dir.isDirectory && !dir.mkdirs()) Timber.e("no data directory")
            val info = DeviceInfo(hardwareId = serial, model = Build.MODEL, appVersion = BuildConfig.VERSION_NAME)
            return HandheldClient.open(dir.absolutePath, secrets, info)
        }
    }

/**
 * Only a privileged app or a device owner may read the serial number since Android 10: any other gets null and the
 * manager types the number of the label.
 */
@SuppressLint("HardwareIds", "MissingPermission")
private fun deviceSerial(): String? =
    try {
        Build.getSerial().takeIf { it.isNotBlank() && it != Build.UNKNOWN }
    } catch (e: SecurityException) {
        Timber.i("serial number not given: %s", e.javaClass.simpleName)
        null
    }
