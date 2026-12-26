package dev.nuagemagique.pilipos

import android.annotation.SuppressLint
import android.content.Intent
import android.os.Bundle
import android.view.KeyEvent
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import dagger.hilt.android.AndroidEntryPoint
import dev.nuagemagique.pilipos.di.AppLifecycleHooks
import dev.nuagemagique.pilipos.engine.EngineService
import dev.nuagemagique.pilipos.kiosk.KioskController
import dev.nuagemagique.pilipos.kiosk.TillTask
import dev.nuagemagique.pilipos.kiosk.UserActivityForwarder
import dev.nuagemagique.pilipos.kiosk.applyImmersive
import dev.nuagemagique.pilipos.shell.ShellRoot
import dev.nuagemagique.pilipos.ui.badge.KeyWedgeSource
import dev.nuagemagique.pilipos.ui.badge.NfcBadgeSource
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import timber.log.Timber
import javax.inject.Inject

/**
 * The single activity (kiosk home, Lock Task). It hosts the Compose shell and the kiosk hooks (PD109,
 * PD110): the owner policies at creation, Lock Task entry and immersive bars on resume, and the
 * forwarding of every touch or key event to the engine as user activity.
 */
@SuppressLint("RestrictedApi")
@AndroidEntryPoint
class MainActivity : ComponentActivity() {
    @Inject
    lateinit var kiosk: KioskController

    @Inject
    lateinit var forwarder: UserActivityForwarder

    @Inject
    lateinit var hooks: AppLifecycleHooks

    @Inject
    lateinit var wedge: KeyWedgeSource

    @Inject
    lateinit var nfc: NfcBadgeSource

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (TillTask.yieldToRunningCopy(this)) return
        kiosk.prepare()
        hooks.activityCreated(this)
        setContent { ShellRoot() }
    }

    private var maintenance: Job? = null

    internal fun openManagerSettings() {
        if (!BuildConfig.DEBUG || maintenance != null || lifecycle.currentState != Lifecycle.State.RESUMED) return
        maintenance =
            lifecycleScope.launch {
                delay(MAINTENANCE_MILLIS)
                kiosk.prepare()
                startActivity(Intent(this@MainActivity, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP))
            }
        try {
            kiosk.openSettings(this)
        } catch (
            @Suppress("TooGenericExceptionCaught") error: RuntimeException,
        ) {
            Timber.w(error, "Cannot start Android Settings")
            finishMaintenance()
            kiosk.relock(this)
            Toast.makeText(this, R.string.plat_update_settings_failed, Toast.LENGTH_LONG).show()
        }
    }

    private fun finishMaintenance() {
        maintenance?.cancel() ?: return
        maintenance = null
        kiosk.prepare()
    }

    override fun onResume() {
        super.onResume()
        finishMaintenance()
        kiosk.relock(this)
        applyImmersive(window)
        hooks.activityResumed(this)
        // Lane 5 (staff badges): the USB wedge replays held keys through this activity, the NFC reader mode runs
        // only while the activity is in the foreground.
        wedge.attach { event -> super.dispatchKeyEvent(event) }
        nfc.attach(this)
        // Q15: the foreground service starts after the relock, while the activity is visible.
        EngineService.start(this)
    }

    override fun onPause() {
        nfc.detach(this)
        wedge.detach()
        super.onPause()
    }

    /**
     * Offers every key event to the USB badge reader first (plan L5-D12): the keys of a possible badge are held and
     * swallowed here, so a scan is neither typed into a field nor counted as user activity. With the reader not
     * `usb` the source passes everything.
     */
    override fun dispatchKeyEvent(event: KeyEvent): Boolean = wedge.dispatch(event) || super.dispatchKeyEvent(event)

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) {
            applyImmersive(window)
            kiosk.refreshState(this)
        }
    }

    /** Called for every touch, key and trackball event: the root interceptor of user activity. */
    override fun onUserInteraction() {
        super.onUserInteraction()
        forwarder.onInteraction()
    }

    private companion object {
        /** How long the debug maintenance shortcut leaves Android Settings open: 5 minutes. */
        const val MAINTENANCE_MILLIS = 300_000L
    }
}
