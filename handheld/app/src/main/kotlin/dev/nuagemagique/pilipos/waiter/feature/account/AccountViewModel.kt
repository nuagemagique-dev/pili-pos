package dev.nuagemagique.pilipos.waiter.feature.account

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dagger.hilt.android.lifecycle.HiltViewModel
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.core.Provider
import dev.nuagemagique.pilipos.waiter.data.AppStore
import dev.nuagemagique.pilipos.waiter.data.errorOrNull
import dev.nuagemagique.pilipos.waiter.di.ApplicationScope
import dev.nuagemagique.pilipos.waiter.i18n.UiText
import dev.nuagemagique.pilipos.waiter.i18n.errorText
import dev.nuagemagique.pilipos.waiter.payment.PaymentApps
import dev.nuagemagique.pilipos.waiter.payment.PaymentController
import dev.nuagemagique.pilipos.waiter.printer.PrinterState
import dev.nuagemagique.pilipos.waiter.printer.ReceiptPrinter
import dev.nuagemagique.pilipos.waiter.ui.feedback.ToastStore
import dev.nuagemagique.pilipos.waiter.ui.format.clockNow
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import javax.inject.Inject

/** What the account sheet asked for when it opened. */
data class DeviceCheck(
    val printer: PrinterState? = null,
    /** The payment app is on the device; null while the provider is not known. */
    val paymentApp: Boolean? = null,
    val checkedAt: String? = null,
)

/** The state of the device, and the two ways out: lock and unlink. */
@HiltViewModel
class AccountViewModel
    @Inject
    constructor(
        private val store: AppStore,
        private val printer: ReceiptPrinter,
        private val apps: PaymentApps,
        private val payments: PaymentController,
        private val toasts: ToastStore,
        @param:ApplicationScope private val scope: CoroutineScope,
    ) : ViewModel() {
        private val state = MutableStateFlow(DeviceCheck())
        val check: StateFlow<DeviceCheck> = state.asStateFlow()

        /** The sheet opened: asks the till and the printer. */
        fun refresh() {
            state.value = DeviceCheck()
            viewModelScope.launch { state.update { it.copy(printer = printer.state()) } }
            viewModelScope.launch {
                store.refreshStatus()
                val provider =
                    store.app.value.status
                        ?.provider
                val installed = provider?.takeIf { it != Provider.NONE }?.let(apps::isInstalled)
                state.update { it.copy(paymentApp = installed, checkedAt = clockNow()) }
            }
        }

        fun lock() {
            scope.launch { store.lock(reason = null) }
        }

        /** Refused while a payment is open: the core would lose it. */
        fun forget() {
            if (payments.unfinished.value.isNotEmpty()) {
                toasts.error(UiText(R.string.hh_account_forget_blocked))
                return
            }
            scope.launch { store.forgetTill().errorOrNull()?.let { toasts.error(errorText(it)) } }
        }
    }
