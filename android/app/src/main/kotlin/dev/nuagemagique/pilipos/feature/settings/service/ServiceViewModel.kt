package dev.nuagemagique.pilipos.feature.settings.service

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.nuagemagique.pilipos.feature.settings.SettingsFeatureEntryPoint
import dev.nuagemagique.pilipos.feature.settings.attempt
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import uniffi.pos_ffi.ServiceSettings

/** What the service panel shows; [settings] is null until the engine answered. */
internal data class ServiceUiState(
    val settings: ServiceSettings? = null,
    val busy: Boolean = false,
    val error: String? = null,
)

/**
 * State holder of the panel "Service" of the settings screen: back to the tables after a round, and the waiting time a
 * table is marked after. The engine owns the values and their limits; a choice is stored at once and a refusal is shown
 * in the panel, the stored value staying as it was.
 */
internal class ServiceViewModel(
    private val entry: SettingsFeatureEntryPoint,
) : ViewModel() {
    private val own = MutableStateFlow(ServiceUiState())

    /** What the panel draws. */
    val state: StateFlow<ServiceUiState> = own.asStateFlow()

    init {
        viewModelScope.launch {
            entry.session().isManager.collect { manager -> if (manager) load() else own.value = ServiceUiState() }
        }
    }

    private suspend fun load() = publish(attempt { entry.gateway().call { engine -> engine.getServiceSettings() } })

    /** Goes back to the tables by itself after "Envoyer en cuisine", or stays on the order. */
    fun setReturnToTables(back: Boolean) = save { it.copy(returnToTables = back) }

    /** Marks a table that waits longer than [minutes]; 0 never marks one. */
    fun setWaitMinutes(minutes: Long) = save { it.copy(tableWaitMinutes = minutes) }

    private fun save(change: (ServiceSettings) -> ServiceSettings) {
        val now = own.value.settings ?: return
        val next = change(now)
        if (own.value.busy || next == now) return
        own.update { it.copy(busy = true, error = null) }
        viewModelScope.launch { publish(attempt { entry.gateway().call { engine -> engine.setServiceSettings(next) } }) }
    }

    private fun publish(result: Result<ServiceSettings>) {
        val text = result.exceptionOrNull()?.let { entry.errors().text(it, entry.settings().language.value) }
        own.update { ServiceUiState(settings = result.getOrNull() ?: it.settings, error = text) }
    }
}
