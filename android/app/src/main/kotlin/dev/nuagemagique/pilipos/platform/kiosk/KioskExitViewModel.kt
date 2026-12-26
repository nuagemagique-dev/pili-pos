package dev.nuagemagique.pilipos.platform.kiosk

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/** What the exit kiosk screen shows. */
sealed interface KioskExitPhase {
    /** The explanation and the exit button. */
    data object Idle : KioskExitPhase

    /** The confirmation dialog is open. */
    data object Confirming : KioskExitPhase

    /** The confirmation is given; the PIN pad is open. */
    data object AskingPin : KioskExitPhase

    /** The exit runs. */
    data object Running : KioskExitPhase

    /** The exit ended with [result]. */
    data class Finished(
        val result: KioskExitResult,
    ) : KioskExitPhase
}

/** Drives the exit kiosk screen: ask, confirm, check the manager's PIN, run once. */
class KioskExitViewModel(
    private val checkPin: suspend (pin: String) -> KioskExit.Confirmed,
    private val exit: suspend (confirmed: KioskExit.Confirmed, stopLockTask: () -> Unit) -> KioskExitResult,
) : ViewModel() {
    private val mutable = MutableStateFlow<KioskExitPhase>(KioskExitPhase.Idle)

    /** The current phase. */
    val phase: StateFlow<KioskExitPhase> = mutable.asStateFlow()

    /** Opens the confirmation dialog. */
    fun ask() {
        if (mutable.value == KioskExitPhase.Idle || mutable.value.isRetryable()) mutable.value = KioskExitPhase.Confirming
    }

    /** Closes the confirmation dialog or the PIN pad without doing anything. */
    fun cancel() {
        val phase = mutable.value
        if (phase == KioskExitPhase.Confirming || phase == KioskExitPhase.AskingPin) mutable.value = KioskExitPhase.Idle
    }

    /** Opens the PIN pad once the dialog is confirmed. */
    fun confirm() {
        if (mutable.value == KioskExitPhase.Confirming) mutable.value = KioskExitPhase.AskingPin
    }

    /**
     * Runs the exit when the engine accepts [pin]; a refusal is thrown, for the pad to show. Nothing runs when the
     * pad was closed meanwhile. [stopLockTask] ends Lock Task on the hosting activity.
     */
    suspend fun submitPin(
        pin: String,
        stopLockTask: () -> Unit,
    ) {
        if (mutable.value != KioskExitPhase.AskingPin) return
        val confirmed = checkPin(pin)
        if (!mutable.compareAndSet(KioskExitPhase.AskingPin, KioskExitPhase.Running)) return
        viewModelScope.launch { mutable.value = KioskExitPhase.Finished(exit(confirmed, stopLockTask)) }
    }

    private fun KioskExitPhase.isRetryable(): Boolean = this is KioskExitPhase.Finished && result is KioskExitResult.Failed
}
