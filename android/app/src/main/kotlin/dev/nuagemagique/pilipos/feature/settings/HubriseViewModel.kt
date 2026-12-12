package dev.nuagemagique.pilipos.feature.settings

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.ui.feedback.ToastVariant
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import uniffi.pos_ffi.Channel
import uniffi.pos_ffi.PosEvent
import kotlinx.coroutines.channels.Channel as EffectChannel

/**
 * State holder of the online orders panel of the settings screen, a port of the script of
 * `ui/src/components/HubriseSettings.vue`.
 *
 * It only works while `IntegrationsStore.hubriseEnabled` is true: it loads when the switch turns on, forgets
 * everything when it turns off, and every command is ignored while it is off. The engine owns every rule; this
 * calls it through the gateway and keeps what the panel shows. [PosEvent.Resync] reloads everything.
 */
@Suppress("TooManyFunctions") // One entry per action of the panel, as the script of HubriseSettings.vue.
internal class HubriseViewModel(
    private val entry: SettingsFeatureEntryPoint,
) : ViewModel() {
    private val settings = entry.settings()
    private val integrations = entry.integrations()
    private val own = MutableStateFlow(HubriseUiState())
    private val effectChannel = EffectChannel<HubriseEffect>(EffectChannel.BUFFERED)

    /** What the panel draws. */
    val state: StateFlow<HubriseUiState> =
        combine(own, integrations.hubriseEnabled, entry.session().isManager) { base, enabled, manager ->
            base.copy(active = enabled, isManager = manager)
        }.stateIn(
            viewModelScope,
            SharingStarted.Eagerly,
            own.value.copy(active = integrations.hubriseEnabled.value, isManager = entry.session().isManager.value),
        )

    /** One-shot effects, each delivered once. */
    val effects: Flow<HubriseEffect> = effectChannel.receiveAsFlow()

    init {
        viewModelScope.launch {
            integrations.hubriseEnabled.collect { enabled ->
                if (enabled) load() else own.value = HubriseUiState()
            }
        }
        viewModelScope.launch {
            entry.events().events.collect { event ->
                if (event is PosEvent.Resync) reload()
            }
        }
    }

    private val enabled: Boolean get() = integrations.hubriseEnabled.value

    // ── Loading ───────────────────────────────────────────────────

    /** Reads the link; a manager then gets the channels (`loadStatus` of the Vue panel). */
    suspend fun load() {
        if (!enabled) return
        val status =
            attempt { entry.gateway().call { engine -> engine.onlineOrdersStatus() } }.getOrElse {
                fail(it)
                return
            }
        own.update { it.copy(status = status) }
        if (status.configured && entry.session().isManager.value) loadChannels()
    }

    private suspend fun reload() {
        if (enabled) load()
    }

    // ── Orders and catalog ────────────────────────────────────────

    /** "Actualiser les commandes": pulls the online orders from pili-api now. */
    fun pullNow() {
        if (!enabled) return
        own.update { it.copy(pulling = true, error = null) }
        viewModelScope.launch {
            attempt { entry.gateway().call { engine -> engine.pullOnlineOrders() } }.fold(
                onSuccess = { read ->
                    entry.toasts().show(text("online_orders_pulled", "count" to read), ToastVariant.Success)
                    effectChannel.send(HubriseEffect.Pulled(read))
                },
                onFailure = { failVisibly(it) },
            )
            own.update { it.copy(pulling = false) }
            load()
        }
    }

    /** "Exporter le catalogue" (managers): sends the menu to pili-api. Never sent by itself. */
    fun exportCatalog() {
        if (!enabled) return
        own.update { it.copy(exporting = true, error = null, lastExport = null) }
        viewModelScope.launch {
            attempt { entry.gateway().call { engine -> engine.exportCatalog() } }.fold(
                onSuccess = { outcome ->
                    own.update { it.copy(lastExport = outcome) }
                    entry.toasts().show(
                        text("catalog_export_done", "products" to outcome.products, "categories" to outcome.categories),
                        if (outcome.issueCount > 0) ToastVariant.Error else ToastVariant.Success,
                    )
                },
                onFailure = { failVisibly(it) },
            )
            own.update { it.copy(exporting = false) }
            load()
        }
    }

    // ── Channels ──────────────────────────────────────────────────

    private suspend fun loadChannels() {
        attempt { entry.gateway().call { engine -> engine.hubriseListChannels() } }.fold(
            onSuccess = { list -> own.update { it.copy(channels = list) } },
            onFailure = { fail(it) },
        )
    }

    /** The text field of the new channel. */
    fun setNewChannel(name: String) {
        own.update { it.copy(newChannel = name) }
    }

    /** The add button: a new platform channel paid `APP`, service charge excluded. A blank name is ignored. */
    fun addChannel() {
        val name = own.value.newChannel.trim()
        if (!enabled || name.isEmpty()) return
        viewModelScope.launch {
            saveChannel(Channel(name, ChannelKind.PLATFORM, ChannelPayment.APP, ChargePolicy.EXCLUDE))
            own.update { it.copy(newChannel = "") }
        }
    }

    /** Saves [channel] (`saveChannel`): the engine releases the orders it held, then the channels are read again. */
    fun saveChannel(channel: Channel) {
        if (!enabled) return
        viewModelScope.launch { saveChannelNow(channel) }
    }

    private suspend fun saveChannelNow(channel: Channel) {
        own.update { it.copy(error = null) }
        attempt { entry.gateway().call { engine -> engine.hubriseSetChannel(channel) } }.fold(
            onSuccess = { released ->
                entry.toasts().show(text("hubrise_channel_saved", "count" to released), ToastVariant.Success)
                effectChannel.send(HubriseEffect.ChannelSaved(released))
            },
            onFailure = { fail(it) },
        )
        loadChannels()
    }

    /** Another kind for [channel]; the payment type follows the kind. */
    fun setChannelKind(
        channel: Channel,
        kind: String,
    ) {
        saveChannel(channel.withKind(kind))
    }

    /** Another payment type for [channel]. */
    fun setChannelPayment(
        channel: Channel,
        paymentType: String,
    ) {
        saveChannel(channel.withPaymentType(paymentType))
    }

    /** Another charge policy for [channel]. */
    fun setChannelChargePolicy(
        channel: Channel,
        policy: String,
    ) {
        saveChannel(channel.withChargePolicy(policy))
    }

    // ── Texts ─────────────────────────────────────────────────────

    private fun fail(error: Throwable) {
        own.update { it.copy(error = entry.errors().text(error, language())) }
    }

    /**
     * A refusal of a button the operator pressed (the pull or the export): the panel's error line sits below the
     * channels, out of sight on a small screen, so the text is also toasted.
     */
    private fun failVisibly(error: Throwable) {
        fail(error)
        own.value.error?.let { entry.toasts().show(it, ToastVariant.Error) }
    }

    private fun language(): AppLanguage = settings.language.value

    private fun text(
        key: String,
        vararg vars: Pair<String, Any>,
    ): String = entry.catalog().text(key, language(), vars.toMap())
}
