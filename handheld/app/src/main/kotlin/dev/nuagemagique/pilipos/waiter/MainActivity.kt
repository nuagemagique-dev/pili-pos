package dev.nuagemagique.pilipos.waiter

import android.os.Bundle
import android.view.MotionEvent
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.toArgb
import dagger.hilt.android.AndroidEntryPoint
import dev.nuagemagique.pilipos.waiter.core.AppLaunch
import dev.nuagemagique.pilipos.waiter.feature.shell.WaiterApp
import dev.nuagemagique.pilipos.waiter.nav.IdleLock
import dev.nuagemagique.pilipos.waiter.payment.PaymentAppContract
import dev.nuagemagique.pilipos.waiter.payment.PaymentHost
import dev.nuagemagique.pilipos.waiter.payment.PaymentLauncher
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliColors
import timber.log.Timber
import javax.inject.Inject

/**
 * The only activity of the app, and the one the payment app answers to.
 *
 * It is never `singleTask`: a tap on the launcher icon would then close the payment app above it and lose the answer.
 */
@AndroidEntryPoint
class MainActivity :
    ComponentActivity(),
    PaymentHost {
    @Inject lateinit var launcher: PaymentLauncher

    @Inject lateinit var start: AppStart

    @Inject lateinit var idle: IdleLock

    // Registered whatever the state: Android delivers the answer to the activity that exists by then.
    private val paymentApp = registerForActivityResult(PaymentAppContract()) { extras -> launcher.answer(extras) }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        launcher.restore(savedInstanceState)
        start.once()
        val ink = PiliColors.Standard.bgPrimary
        enableEdgeToEdge(SystemBarStyle.dark(ink.toArgb()), SystemBarStyle.dark(ink.toArgb()))
        setContent {
            Box(Modifier.fillMaxSize().background(ink).safeDrawingPadding()) { WaiterApp() }
        }
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        launcher.save(outState)
    }

    override fun onResume() {
        super.onResume()
        launcher.resumed(this)
    }

    override fun onPause() {
        launcher.paused(this)
        super.onPause()
    }

    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        idle.touch()
        return super.dispatchTouchEvent(event)
    }

    /**
     * Whatever Android refuses the launch with (no such app, an activity that is not exported, a permission) means that
     * the payment app did not open. Left uncaught it would end the app, which asks again at its next start.
     */
    @Suppress("TooGenericExceptionCaught")
    override fun open(launch: AppLaunch): Boolean =
        try {
            paymentApp.launch(launch)
            true
        } catch (e: RuntimeException) {
            Timber.e(e, "payment app not opened")
            false
        }
}
