package dev.nuagemagique.pilipos.platform.support

import android.Manifest
import android.app.Application
import android.app.admin.DevicePolicyManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ApplicationInfo
import android.content.pm.PackageInfo
import android.content.pm.Signature
import android.content.pm.SigningInfo
import android.provider.Settings
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.kiosk.KioskController
import dev.nuagemagique.pilipos.provisioning.DeviceOwner
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadow.api.Shadow
import org.robolectric.shadows.ShadowSigningInfo
import java.security.MessageDigest

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class)
class RustDeskToolTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private val manager: DevicePolicyManager = context.getSystemService(DevicePolicyManager::class.java)
    private val deviceOwner = DeviceOwner(context)
    private val admin = deviceOwner.adminComponent
    private val kiosk = KioskController(context, deviceOwner)
    private val tool = RustDeskTool(context, deviceOwner, kiosk)

    private fun install() {
        val signing = Shadow.newInstanceOf(SigningInfo::class.java)
        Shadow.extract<ShadowSigningInfo>(signing).setSignatures(arrayOf(Signature(SIGNATURE)))
        shadowOf(context.packageManager).installPackage(
            PackageInfo().apply {
                packageName = RustDeskTool.PACKAGE
                signingInfo = signing
                applicationInfo =
                    ApplicationInfo().apply {
                        packageName = RustDeskTool.PACKAGE
                        flags = ApplicationInfo.FLAG_INSTALLED
                    }
            },
        )
        val main = ComponentName(RustDeskTool.PACKAGE, "${RustDeskTool.PACKAGE}.MainActivity")
        shadowOf(context.packageManager).addActivityIfNotPresent(main)
        shadowOf(context.packageManager).addIntentFilterForActivity(
            main,
            IntentFilter(Intent.ACTION_MAIN).apply { addCategory(Intent.CATEGORY_LAUNCHER) },
        )
    }

    private fun notifications(): Int = manager.getPermissionGrantState(admin, RustDeskTool.PACKAGE, Manifest.permission.POST_NOTIFICATIONS)

    private fun services(): String? = Settings.Secure.getString(context.contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES)

    @Test
    fun itIsAvailableOnlyInTheKioskWithTheAppInstalled() {
        assertFalse(tool.isAvailable())
        shadowOf(manager).setDeviceOwner(admin)
        assertFalse(tool.isAvailable())
        install()
        assertTrue(tool.isAvailable())
    }

    @Test
    fun itDoesNotOpenOutsideTheKiosk() {
        install()
        assertEquals(SupportProblem.NOT_OWNER, assertThrows(SupportToolException::class.java) { tool.open() }.problem)
    }

    @Test
    fun itDoesNotOpenAnAppThatIsNotThere() {
        shadowOf(manager).setDeviceOwner(admin)
        assertEquals(SupportProblem.NOT_INSTALLED, assertThrows(SupportToolException::class.java) { tool.open() }.problem)
    }

    @Test
    fun anAppWithAnotherSignatureIsNotOpened() {
        shadowOf(manager).setDeviceOwner(admin)
        install()
        assertEquals(SupportProblem.NOT_GENUINE, assertThrows(SupportToolException::class.java) { tool.open() }.problem)
        assertFalse(kiosk.hasGuest)
        assertTrue(manager.isApplicationHidden(admin, RustDeskTool.PACKAGE))
    }

    @Test
    fun theOfficialAppOpensWithControlAndWithoutMicrophone() {
        shadowOf(manager).setDeviceOwner(admin)
        install()
        tool.close()
        tool.expectedCertificate = sha256(Signature(SIGNATURE).toByteArray())
        assertTrue(tool.open())
        assertFalse(manager.isApplicationHidden(admin, RustDeskTool.PACKAGE))
        assertFalse(manager.isPackageSuspended(admin, RustDeskTool.PACKAGE))
        assertEquals(DevicePolicyManager.PERMISSION_GRANT_STATE_GRANTED, notifications())
        assertTrue(kiosk.hasGuest)
        assertEquals(RustDeskTool.INPUT_SERVICE, services())
        val started = shadowOf(context as Application).broadcastIntents.single { it.action == RustDeskTool.START_ACTION }
        assertEquals(ComponentName(RustDeskTool.PACKAGE, RustDeskTool.START_RECEIVER), started.component)
        assertNull(shadowOf(context).nextStartedActivity)
        assertEquals(
            DevicePolicyManager.PERMISSION_GRANT_STATE_DENIED,
            manager.getPermissionGrantState(admin, RustDeskTool.PACKAGE, Manifest.permission.RECORD_AUDIO),
        )
    }

    private fun sha256(bytes: ByteArray): String = MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }

    @Test
    fun showLetsTheAppInAndCloseTakesItOutAndEndsIt() {
        shadowOf(manager).setDeviceOwner(admin)
        install()
        tool.show()
        assertArrayEquals(
            arrayOf(context.packageName, RustDeskTool.PACKAGE, RustDeskTool.SYSTEM_UI),
            manager.getLockTaskPackages(admin),
        )
        Settings.Secure.putString(
            context.contentResolver,
            Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES,
            "a.b/.C:${RustDeskTool.INPUT_SERVICE}",
        )
        tool.close()
        assertEquals("a.b/.C", services())
        assertArrayEquals(arrayOf(context.packageName), manager.getLockTaskPackages(admin))
        assertTrue(manager.isPackageSuspended(admin, RustDeskTool.PACKAGE))
        assertEquals(DevicePolicyManager.PERMISSION_GRANT_STATE_DENIED, notifications())
        // Never hidden between two sessions: Android would forget what the bench allowed.
        assertFalse(manager.isApplicationHidden(admin, RustDeskTool.PACKAGE))
        tool.close()
    }

    @Test
    fun retireAlsoHidesTheApp() {
        shadowOf(manager).setDeviceOwner(admin)
        install()
        tool.retire()
        assertTrue(manager.isApplicationHidden(admin, RustDeskTool.PACKAGE))
    }

    @Test
    fun closeIsHarmlessWithoutTheApp() {
        tool.close()
        shadowOf(manager).setDeviceOwner(admin)
        tool.close()
        assertFalse(kiosk.hasGuest)
    }

    private companion object {
        const val SIGNATURE = "abcd"
    }
}
