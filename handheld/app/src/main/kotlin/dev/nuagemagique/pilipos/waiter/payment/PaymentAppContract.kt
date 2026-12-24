package dev.nuagemagique.pilipos.waiter.payment

import android.content.Context
import android.content.Intent
import androidx.activity.result.contract.ActivityResultContract
import dev.nuagemagique.pilipos.waiter.core.AppLaunch

/**
 * Opens the payment app and gives back what it returned: every extra as text, null when it returned nothing. The
 * result code is not read here, the core decides from the extras.
 */
class PaymentAppContract : ActivityResultContract<AppLaunch, Map<String, String>?>() {
    override fun createIntent(
        context: Context,
        input: AppLaunch,
    ): Intent = input.toIntent(context.packageName)

    override fun parseResult(
        resultCode: Int,
        intent: Intent?,
    ): Map<String, String>? {
        val extras = intent?.extras ?: return null
        // The payment app may return numbers or booleans: their text is what the core reads.
        @Suppress("DEPRECATION")
        return extras.keySet().mapNotNull { key -> extras.get(key)?.let { key to it.toString() } }.toMap()
    }
}
