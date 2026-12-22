package dev.nuagemagique.pilipos.feature.settings.staffswitch

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.nuagemagique.pilipos.feature.settings.SettingsFeatureEntryPoint
import dev.nuagemagique.pilipos.feature.settings.attempt
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** What the staff switch panel shows. */
internal data class StaffSwitchUiState(
    val enabled: Boolean = false,
    val busy: Boolean = false,
    val error: String? = null,
)

/**
 * State holder of the panel "Changer de personne d'un appui" of the settings screen. The option lives in the engine and
 * is shared through the session store, because the header, the login screen and the manager's confirmations follow it.
 */
internal class StaffSwitchViewModel(
    private val entry: SettingsFeatureEntryPoint,
) : ViewModel() {
    private val own = MutableStateFlow(StaffSwitchUiState())
    private val option = entry.session().staffSwitch

    /** What the panel draws. */
    val state: StateFlow<StaffSwitchUiState> =
        combine(own, option) { base, value -> base.copy(enabled = value.enabled) }
            .stateIn(viewModelScope, SharingStarted.Eagerly, own.value.copy(enabled = option.value.enabled))

    init {
        viewModelScope.launch { entry.session().loadStaffSwitch() }
    }

    /** Turns the option on or off; a refusal is shown in the panel and nothing changes. */
    fun setEnabled(enabled: Boolean) {
        if (own.value.busy || enabled == option.value.enabled) return
        own.update { it.copy(busy = true, error = null) }
        viewModelScope.launch {
            val failure = attempt { entry.session().setStaffSwitch(enabled) }.exceptionOrNull()
            val text = failure?.let { entry.errors().text(it, entry.settings().language.value) }
            own.update { it.copy(busy = false, error = text) }
        }
    }
}
