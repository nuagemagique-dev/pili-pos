package dev.nuagemagique.pilipos.feature.settings.fdmtoken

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

/**
 * State holder of the FDM token panel of the settings screen (Android only).
 *
 * Managers only: it reads the state of the token when a manager is logged in and forgets everything otherwise. The
 * engine owns every rule (who may set it, what a token is) and logs each change. The token is handed to the engine and
 * kept nowhere here; the FDM is asked again right after, so its light says whether it takes the token.
 */
internal class FdmTokenViewModel(
    private val entry: SettingsFeatureEntryPoint,
) : ViewModel() {
    private val own = MutableStateFlow(FdmTokenUiState())

    /** What the panel draws. */
    val state: StateFlow<FdmTokenUiState> =
        combine(own, entry.session().isManager) { base, manager -> base.copy(manager = manager) }
            .stateIn(viewModelScope, SharingStarted.Eagerly, own.value.copy(manager = entry.session().isManager.value))

    init {
        viewModelScope.launch {
            entry.session().isManager.collect { manager ->
                own.value = FdmTokenUiState()
                if (manager) load()
            }
        }
    }

    private suspend fun load() {
        attempt { entry.gateway().call { engine -> engine.getFdmTokenState() } }.fold(
            onSuccess = { stored -> own.update { it.copy(stored = stored) } },
            onFailure = { fail(it) },
        )
    }

    /** Opens the keypad. */
    fun enter() = own.update { if (it.stored != null && !it.busy) it.copy(entering = true, saved = false, error = null) else it }

    /** Closes the keypad; what was typed is lost. */
    fun cancel() = own.update { it.copy(entering = false) }

    /** Hands [token] to the engine, then asks the FDM again. */
    fun confirm(token: String) {
        if (own.value.busy) return
        own.update { it.copy(entering = false, busy = true, error = null) }
        viewModelScope.launch {
            attempt { entry.gateway().call { engine -> engine.setFdmToken(token) } }.fold(
                onSuccess = { stored ->
                    own.update { it.copy(stored = stored, saved = true) }
                    entry.fdm().checkNow()
                },
                onFailure = { fail(it) },
            )
            own.update { it.copy(busy = false) }
        }
    }

    private fun fail(error: Throwable) {
        own.update { it.copy(error = entry.errors().text(error, entry.settings().language.value)) }
    }
}
