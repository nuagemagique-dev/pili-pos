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

    /** The exit runs. */
    data object Running : KioskExitPhase

    /** The exit ended with [result]. */
    data class Finished(
        val result: KioskExitResult,
    ) : KioskExitPhase
}

/** Drives the exit kiosk screen: ask, confirm, run once. */
class KioskExitViewModel(
    private val exit: suspend (stopLockTask: () -> Unit) -> KioskExitResult,
) : ViewModel() {
    private val mutable = MutableStateFlow<KioskExitPhase>(KioskExitPhase.Idle)

    /** The current phase. */
    val phase: StateFlow<KioskExitPhase> = mutable.asStateFlow()

    /** Opens the confirmation dialog. */
    fun ask() {
        if (mutable.value == KioskExitPhase.Idle || mutable.value.isRetryable()) mutable.value = KioskExitPhase.Confirming
    }

    /** Closes the confirmation dialog without doing anything. */
    fun cancel() {
        if (mutable.value == KioskExitPhase.Confirming) mutable.value = KioskExitPhase.Idle
    }

    /** Runs the exit once the dialog is confirmed; [stopLockTask] ends Lock Task on the hosting activity. */
    fun confirm(stopLockTask: () -> Unit) {
        if (mutable.value != KioskExitPhase.Confirming) return
        mutable.value = KioskExitPhase.Running
        viewModelScope.launch { mutable.value = KioskExitPhase.Finished(exit(stopLockTask)) }
    }

    private fun KioskExitPhase.isRetryable(): Boolean = this is KioskExitPhase.Finished && result is KioskExitResult.Failed
}
