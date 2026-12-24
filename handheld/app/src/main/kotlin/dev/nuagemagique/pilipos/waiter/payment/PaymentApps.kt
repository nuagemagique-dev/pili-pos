package dev.nuagemagique.pilipos.waiter.payment

import android.content.Context
import android.content.Intent
import dagger.hilt.android.qualifiers.ApplicationContext
import dev.nuagemagique.pilipos.waiter.core.AppLaunch
import dev.nuagemagique.pilipos.waiter.core.Provider
import javax.inject.Inject

/** Whether the app that takes the card is on this device. */
interface PaymentApps {
    fun isInstalled(provider: Provider): Boolean
}

/** The charge of `WorldlineTap` in `crates/pos-softpos`; the manifest makes the package visible. */
internal const val WORLDLINE_ACTION: String = "com.worldline.payment.action.PROCESS_TRANSACTION"
internal const val WORLDLINE_PACKAGE: String = "eu.softpos.softposwrapper.wl"

class AndroidPaymentApps
    @Inject
    constructor(
        @param:ApplicationContext private val context: Context,
    ) : PaymentApps {
        override fun isInstalled(provider: Provider): Boolean {
            val probe =
                when (provider) {
                    Provider.NONE -> return false
                    // Null in a release build, which has no simulator.
                    Provider.SIMULATOR -> SimulatorAction?.let { Intent(it).setPackage(context.packageName) }
                    Provider.WORLDLINE_TAP -> Intent(WORLDLINE_ACTION).setPackage(WORLDLINE_PACKAGE)
                }
            return probe != null && context.packageManager.resolveActivity(probe, 0) != null
        }
    }

/** Exactly the intent of the core: its action, its package (this app when it names none) and its text extras. */
internal fun AppLaunch.toIntent(ownPackage: String): Intent =
    Intent(action).setPackage(`package` ?: ownPackage).also { intent ->
        // Not apply: there `extras` would be those of the new intent.
        extras.forEach { (name, value) -> intent.putExtra(name, value) }
    }
