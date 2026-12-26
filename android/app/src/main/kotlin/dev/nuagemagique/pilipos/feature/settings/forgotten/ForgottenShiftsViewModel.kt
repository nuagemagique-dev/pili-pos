package dev.nuagemagique.pilipos.feature.settings.forgotten

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.nuagemagique.pilipos.feature.settings.SettingsFeatureEntryPoint
import dev.nuagemagique.pilipos.feature.settings.attempt
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import uniffi.pos_ffi.ForgottenShift

/** The hour of [shift] being given or corrected by a manager. */
internal data class ShiftHourEdit(
    val shift: ForgottenShift,
    val busy: Boolean = false,
    val error: String? = null,
)

/** What the panel "Départs oubliés" shows; [shifts] is null until the engine answered. */
internal data class ForgottenShiftsUiState(
    val shifts: List<ForgottenShift>? = null,
    val edit: ShiftHourEdit? = null,
    val error: String? = null,
)

/**
 * State holder of the panel "Départs oubliés" of the settings screen (managers): the shifts that ran over the end of their
 * day and the hour the people really left at. Giving an hour signs nothing; the engine checks it.
 */
internal class ForgottenShiftsViewModel(
    private val entry: SettingsFeatureEntryPoint,
) : ViewModel() {
    private val own = MutableStateFlow(ForgottenShiftsUiState())

    /** What the panel draws. */
    val state: StateFlow<ForgottenShiftsUiState> = own.asStateFlow()

    /** Reads the list again; nothing for anybody but a manager. A failure keeps the list shown. */
    fun refresh() {
        if (!entry.session().isManager.value) {
            own.value = ForgottenShiftsUiState()
            return
        }
        viewModelScope.launch {
            val read = attempt { entry.gateway().call { engine -> engine.listForgottenShifts() } }
            own.update { it.copy(shifts = read.getOrNull() ?: it.shifts, error = read.exceptionOrNull()?.let(::textOf)) }
        }
    }

    /** Opens the pad on the hour of [shift]. */
    fun edit(shift: ForgottenShift) = own.update { it.copy(edit = ShiftHourEdit(shift)) }

    /** Closes the pad, nothing changed. */
    fun cancel() = own.update { if (it.edit?.busy == true) it else it.copy(edit = null) }

    /** Stores [leftAt] ("HH:MM") for the shift being edited; a refusal stays on the pad. */
    fun confirm(leftAt: String) {
        val edit = own.value.edit
        if (edit == null || edit.busy) return
        own.update { it.copy(edit = edit.copy(busy = true, error = null)) }
        viewModelScope.launch {
            attempt { entry.gateway().call { engine -> engine.setShiftLeftAt(edit.shift.shiftId, leftAt) } }.fold(
                onSuccess = { own.value = ForgottenShiftsUiState(shifts = it) },
                onFailure = { refused -> own.update { it.copy(edit = edit.copy(busy = false, error = textOf(refused))) } },
            )
        }
    }

    private fun textOf(error: Throwable): String = entry.errors().text(error, entry.settings().language.value)
}
