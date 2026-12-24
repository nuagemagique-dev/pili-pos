package dev.nuagemagique.pilipos.platform.support

import android.Manifest
import android.app.admin.DevicePolicyManager
import android.content.Context
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.provider.Settings
import dagger.hilt.android.qualifiers.ApplicationContext
import dev.nuagemagique.pilipos.MainActivity
import dev.nuagemagique.pilipos.kiosk.KioskController
import dev.nuagemagique.pilipos.provisioning.DeviceOwner
import timber.log.Timber
import java.security.MessageDigest
import javax.inject.Inject
import javax.inject.Singleton

/** Why RustDesk did not open. */
enum class SupportProblem {
    /** The till is out of the kiosk: nothing could close RustDesk again, so it is not opened. */
    NOT_OWNER,

    /** RustDesk is not on this device. */
    NOT_INSTALLED,

    /** An app has RustDesk's name but not its signature. */
    NOT_GENUINE,

    /** Android refused to show it. */
    NOT_OPENED,
}

/** RustDesk did not open; [problem] says why. */
class SupportToolException(
    val problem: SupportProblem,
    cause: Throwable? = null,
) : Exception("remote support: $problem", cause)

/** The remote support app of the device: a seam so that [RemoteSupport] is tested without a device. */
interface SupportTool {
    /** True when a session can be started: the app is there and this till can close it again. */
    fun isAvailable(): Boolean

    /**
     * Makes the app usable and starts its screen sharing, without showing it.
     *
     * @return true when the technician can also act on the screen, false when they can only see it
     * @throws SupportToolException when it cannot be shown; the caller then calls [close]
     */
    fun open(): Boolean

    /** Shows the app during a session, for the technician who sets it up. */
    fun show()

    /** Ends the app and puts it out of reach. Harmless when it is closed already or not installed. */
    fun close()
}

/**
 * RustDesk on Android (docs/android/REMOTE_SUPPORT.md).
 *
 * Outside a session the package is hidden (`setApplicationHidden`): its process is stopped, it does not start
 * with the device and nobody can open it. A session shows it, checks its signature, lets it into the kiosk
 * and turns on its accessibility service, which carries out the technician's taps; the end of the session undoes
 * all of it. The microphone is refused to it for good.
 *
 * The accessibility service is a secure setting: the installer grants `WRITE_SECURE_SETTINGS` once with adb
 * (`scripts/android/install_remote_support.sh`). Without it the technician sees the screen and cannot act.
 */
@Singleton
class RustDeskTool
    @Inject
    constructor(
        @param:ApplicationContext private val context: Context,
        private val deviceOwner: DeviceOwner,
        private val kiosk: KioskController,
    ) : SupportTool {
        private val manager: DevicePolicyManager
            get() = context.getSystemService(DevicePolicyManager::class.java)

        /** The certificate RustDesk must be signed with; a test signs its stand-in with its own. */
        internal var expectedCertificate: String = CERTIFICATE_SHA256

        private val admin get() = deviceOwner.adminComponent

        override fun isAvailable(): Boolean = deviceOwner.isDeviceOwner() && isInstalled()

        override fun open(): Boolean {
            if (!deviceOwner.isDeviceOwner()) throw SupportToolException(SupportProblem.NOT_OWNER)
            if (!isInstalled()) throw SupportToolException(SupportProblem.NOT_INSTALLED)
            manager.setApplicationHidden(admin, PACKAGE, false)
            if (!isGenuine()) throw SupportToolException(SupportProblem.NOT_GENUINE)
            step("notifications") { grant(Manifest.permission.POST_NOTIFICATIONS, DevicePolicyManager.PERMISSION_GRANT_STATE_GRANTED) }
            step("microphone") { grant(Manifest.permission.RECORD_AUDIO, DevicePolicyManager.PERMISSION_GRANT_STATE_DENIED) }
            val control = step("accessibility on") { setInputService(true) }
            startSharing()
            return control
        }

        /**
         * Starts RustDesk's sharing service the way a boot does, so that the till stays in front. It works on a till
         * prepared at the bench ("Start on boot", a permanent password, the two adb grants); RustDesk ignores it
         * otherwise and answers nothing, so the screen also offers [show].
         */
        @Suppress("TooGenericExceptionCaught")
        private fun startSharing() {
            try {
                kiosk.admitGuests(listOf(PACKAGE, SYSTEM_UI))
                context.sendBroadcast(
                    Intent(START_ACTION)
                        .setClassName(PACKAGE, START_RECEIVER)
                        .addFlags(Intent.FLAG_INCLUDE_STOPPED_PACKAGES or Intent.FLAG_RECEIVER_FOREGROUND),
                )
            } catch (e: Exception) {
                throw SupportToolException(SupportProblem.NOT_OPENED, e)
            }
        }

        @Suppress("TooGenericExceptionCaught")
        override fun show() {
            try {
                val launch = checkNotNull(context.packageManager.getLaunchIntentForPackage(PACKAGE)) { "no launch activity" }
                kiosk.admitGuests(listOf(PACKAGE, SYSTEM_UI))
                context.startActivity(launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            } catch (e: Exception) {
                throw SupportToolException(SupportProblem.NOT_OPENED, e)
            }
        }

        override fun close() {
            step("accessibility off") { setInputService(false) }
            if (!deviceOwner.isDeviceOwner() || !isInstalled()) return
            if (kiosk.hasGuest) {
                // RustDesk may be in front: the till comes back before its window goes.
                step("till to front") {
                    context.startActivity(
                        Intent(context, MainActivity::class.java)
                            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP),
                    )
                }
                step("leave the kiosk") { kiosk.dismissGuests() }
            }
            step("hide") {
                manager.setApplicationHidden(admin, PACKAGE, true)
                check(manager.isApplicationHidden(admin, PACKAGE)) { "still shown" }
            }
        }

        /** Installed for this user, hidden or not (a hidden package only answers with `MATCH_UNINSTALLED_PACKAGES`). */
        private fun isInstalled(): Boolean =
            try {
                val flags = PackageManager.ApplicationInfoFlags.of(PackageManager.MATCH_UNINSTALLED_PACKAGES.toLong())
                context.packageManager.getApplicationInfo(PACKAGE, flags).flags and ApplicationInfo.FLAG_INSTALLED != 0
            } catch (
                @Suppress("SwallowedException") e: PackageManager.NameNotFoundException,
            ) {
                false
            }

        /** Signed by [expectedCertificate] and by nobody else. */
        private fun isGenuine(): Boolean {
            val flags = PackageManager.PackageInfoFlags.of(PackageManager.GET_SIGNING_CERTIFICATES.toLong())
            val signers =
                context.packageManager
                    .getPackageInfo(PACKAGE, flags)
                    .signingInfo
                    ?.apkContentsSigners
                    .orEmpty()
            return signers.map { sha256(it.toByteArray()) } == listOf(expectedCertificate)
        }

        private fun grant(
            permission: String,
            state: Int,
        ) {
            check(manager.setPermissionGrantState(admin, PACKAGE, permission, state)) { "$permission refused" }
        }

        /** Adds RustDesk's input service to the enabled accessibility services, or takes it out; the others stay. */
        private fun setInputService(on: Boolean) {
            val resolver = context.contentResolver
            val now =
                Settings.Secure
                    .getString(resolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES)
                    .orEmpty()
                    .split(SEPARATOR)
                    .filter { it.isNotEmpty() }
            val others = now.filterNot { it.startsWith("$PACKAGE/") }
            if (!on && others.size == now.size) return
            val next = if (on) others + INPUT_SERVICE else others
            Settings.Secure.putString(resolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES, next.joinToString(SEPARATOR))
            Settings.Secure.putInt(resolver, Settings.Secure.ACCESSIBILITY_ENABLED, if (next.isEmpty()) 0 else 1)
        }

        /** Runs [block]; a refusal is logged and answers false, and the next step still runs. */
        @Suppress("TooGenericExceptionCaught")
        private fun step(
            name: String,
            block: () -> Unit,
        ): Boolean =
            try {
                block()
                true
            } catch (e: Exception) {
                Timber.w(e, "remote support: %s failed (%s)", name, e.javaClass.simpleName)
                false
            }

        companion object {
            /** RustDesk's Android package. */
            const val PACKAGE = "com.carriez.flutter_hbb"

            /** Its accessibility service, which carries out the remote taps. */
            const val INPUT_SERVICE = "$PACKAGE/$PACKAGE.InputService"

            /** Its receiver that starts the sharing service at boot; [START_ACTION] does the same at any time (1.4.9). */
            const val START_RECEIVER = "$PACKAGE.BootReceiver"
            const val START_ACTION = "$PACKAGE.DEBUG_BOOT_COMPLETED"

            /** SHA-256 of the certificate that signs the official RustDesk releases on GitHub. */
            const val CERTIFICATE_SHA256 = "e92d44ba9b65003c7340683b0a9234f617c1b23a1dd90e89f7d04170b72bfc86"

            /** Shows Android's screen sharing question, which Lock Task blocks like any other app's screen. */
            const val SYSTEM_UI = "com.android.systemui"

            private const val SEPARATOR = ":"

            private fun sha256(bytes: ByteArray): String =
                MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }
        }
    }
