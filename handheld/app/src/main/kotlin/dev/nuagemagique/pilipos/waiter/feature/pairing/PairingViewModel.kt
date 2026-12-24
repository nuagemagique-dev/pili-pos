package dev.nuagemagique.pilipos.waiter.feature.pairing

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dagger.hilt.android.lifecycle.HiltViewModel
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.core.ErrorView
import dev.nuagemagique.pilipos.waiter.data.Answer
import dev.nuagemagique.pilipos.waiter.data.AppStore
import dev.nuagemagique.pilipos.waiter.data.valueOrNull
import dev.nuagemagique.pilipos.waiter.i18n.UiText
import dev.nuagemagique.pilipos.waiter.i18n.errorOf
import dev.nuagemagique.pilipos.waiter.i18n.errorText
import dev.nuagemagique.pilipos.waiter.ui.feedback.ToastStore
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import javax.inject.Inject

/** Every pairing code of the till starts like this; any other QR code is not for this app. */
private const val PILI_CODE = "PILI"
private const val SERIAL_MAX = 64
private val Serial = Regex("[A-Za-z0-9._:-]{4,64}")

enum class PairingStep { SERIAL, SCAN, REFUSED }

data class PairingState(
    val step: PairingStep = PairingStep.SCAN,
    /** Android does not give the number: it is typed first, which adds a step. */
    val typed: Boolean = false,
    val serial: String = "",
    val working: Boolean = false,
    val error: ErrorView? = null,
) {
    val serialOk: Boolean get() = Serial.matches(serial)
}

/** Links this device to a till: its serial number when Android keeps it, then the code on the screen of the till. */
@HiltViewModel
class PairingViewModel
    @Inject
    constructor(
        private val store: AppStore,
        private val toasts: ToastStore,
    ) : ViewModel() {
        private val state = MutableStateFlow(first())
        val pairing: StateFlow<PairingState> = state.asStateFlow()

        private fun first(): PairingState {
            val typed = store.serial == null
            return PairingState(step = if (typed) PairingStep.SERIAL else PairingStep.SCAN, typed = typed)
        }

        fun type(serial: String) = state.update { it.copy(serial = serial.trim().uppercase().take(SERIAL_MAX)) }

        fun toScan() = state.update { if (!it.typed || it.serialOk) it.copy(step = PairingStep.SCAN, error = null) else it }

        fun toSerial() = state.update { if (it.typed && !it.working) it.copy(step = PairingStep.SERIAL, error = null) else it }

        /** A code in front of the camera. Each one is tried once: it is worth a single pairing. */
        fun scanned(code: String) {
            val now = state.value
            if (now.working || now.step != PairingStep.SCAN) return
            if (!code.startsWith(PILI_CODE)) {
                if (toasts.toast.value == null) toasts.error(errorText(errorOf("qr_invalid")))
                return
            }
            state.update { it.copy(working = true, error = null) }
            viewModelScope.launch { pair(code, now.serial.takeIf { now.typed }) }
        }

        private suspend fun pair(
            code: String,
            serial: String?,
        ) {
            when (val answer = store.ask { it.pair(code, serial) }) {
                is Answer.Failed ->
                    state.update { it.copy(working = false, step = PairingStep.REFUSED, error = answer.error) }
                is Answer.Ok -> {
                    val status = store.refreshStatus().valueOrNull()
                    store.refreshPhase()
                    state.value = first()
                    if (status != null) toasts.success(UiText(R.string.hh_pair_done, status.tillName, status.deviceName))
                }
            }
        }
    }
