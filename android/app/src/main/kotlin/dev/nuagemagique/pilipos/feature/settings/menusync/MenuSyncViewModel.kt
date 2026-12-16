package dev.nuagemagique.pilipos.feature.settings.menusync

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.nuagemagique.pilipos.engine.refetches
import dev.nuagemagique.pilipos.feature.settings.SettingsFeatureEntryPoint
import dev.nuagemagique.pilipos.feature.settings.attempt
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.ui.feedback.ToastVariant
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/**
 * State holder of the menu sync panel of the settings screen, a port of `ui/src/stores/catalogSync.ts` and of the
 * script of `ui/src/components/CatalogSyncPanel.vue` (catalog sync step 4).
 *
 * Managers only: it loads when a manager is logged in and forgets everything otherwise. Independent of the online
 * orders switch. The engine owns the sync; this reads its status (at start, on a menu change or a resync, after
 * every press and every 30 s while the panel is shown) and runs one pass on "Synchroniser le menu".
 */
internal class MenuSyncViewModel(
    private val entry: SettingsFeatureEntryPoint,
) : ViewModel() {
    private val own = MutableStateFlow(MenuSyncUiState())
    private var polling: Job? = null

    /** What the panel draws. */
    val state: StateFlow<MenuSyncUiState> =
        combine(own, entry.session().isManager) { base, manager -> base.copy(isManager = manager) }
            .stateIn(viewModelScope, SharingStarted.Eagerly, own.value.copy(isManager = entry.session().isManager.value))

    init {
        viewModelScope.launch {
            entry.session().isManager.collect { manager ->
                if (manager) load() else own.value = MenuSyncUiState()
            }
        }
        viewModelScope.launch {
            // A pass of the worker that changed the menu, or a resync: the state moved too.
            entry.events().events.collect { event -> if (event.refetches) load() }
        }
    }

    /** Reads the status; a failure keeps the previous one and says why (`load` of the store). */
    suspend fun load() {
        if (!entry.session().isManager.value) return
        attempt { entry.gateway().call { engine -> engine.catalogSyncStatus() } }.fold(
            onSuccess = { status ->
                own.update {
                    it.copy(
                        status = status,
                        loadError = null,
                        errorText = syncErrorText(status.error, status.errorDetail, texts()),
                    )
                }
            },
            onFailure = { failure -> own.update { it.copy(loadError = entry.errors().text(failure, language())) } },
        )
    }

    /** Reads the status every [STATUS_REFRESH_MS] while the panel is shown; a second call changes nothing. */
    fun startPolling() {
        if (polling?.isActive == true) return
        polling =
            viewModelScope.launch {
                while (true) {
                    delay(STATUS_REFRESH_MS)
                    load()
                }
            }
    }

    /** Stops the periodic reading (the panel left the screen); [startPolling] starts it again. */
    fun stopPolling() {
        polling?.cancel()
        polling = null
    }

    /** The retry button of the load error. */
    fun retry() {
        viewModelScope.launch { load() }
    }

    /**
     * "Synchroniser le menu": one pass now, the status read again afterwards, also after a failure. A second press
     * while a pass runs does nothing. A failed pass is not an exception: its code comes in the outcome.
     */
    fun syncNow() {
        if (own.value.syncing || !entry.session().isManager.value) return
        own.update { it.copy(syncing = true) }
        viewModelScope.launch {
            attempt { entry.gateway().call { engine -> engine.syncCatalogNow() } }.fold(
                onSuccess = { outcome ->
                    own.update { it.copy(lastOutcome = outcome) }
                    val failed = syncErrorText(outcome.error, outcome.errorDetail, texts())
                    if (failed != null) {
                        entry.toasts().show(failed, ToastVariant.Error, SYNC_ERROR_TOAST_MS)
                    } else {
                        val toast = outcomeToast(outcome)
                        entry.toasts().show(entry.catalog().text(toast.key, language(), toast.vars), toast.variant, toast.ttlMs)
                    }
                },
                onFailure = { failure ->
                    entry.toasts().show(entry.errors().text(failure, language()), ToastVariant.Error, SYNC_ERROR_TOAST_MS)
                },
            )
            own.update { it.copy(syncing = false) }
            load()
        }
    }

    private fun language(): AppLanguage = entry.settings().language.value

    private fun texts(): SyncTexts {
        val lang = language()
        val catalog = entry.catalog()
        return SyncTexts(
            text = { key, vars -> catalog.text(key, lang, vars) },
            has = catalog::has,
            describe = { raw -> entry.errors().textRaw(raw, lang) },
        )
    }
}
