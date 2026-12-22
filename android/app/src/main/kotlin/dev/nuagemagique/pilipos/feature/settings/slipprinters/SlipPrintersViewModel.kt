package dev.nuagemagique.pilipos.feature.settings.slipprinters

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
import uniffi.pos_ffi.SlipPrinters

/**
 * State holder of the bar / kitchen printers panel, a port of the script of `SlipPrintersSettings.vue`.
 *
 * Managers only: it loads when a manager is logged in and forgets everything otherwise. The engine owns the rules; this
 * keeps the draft and sends it back whole.
 */
@Suppress("TooManyFunctions") // One function per control of the panel.
internal class SlipPrintersViewModel(
    private val entry: SettingsFeatureEntryPoint,
) : ViewModel() {
    private val own = MutableStateFlow(SlipPrintersUiState())

    /** What the panel draws. */
    val state: StateFlow<SlipPrintersUiState> =
        combine(own, entry.session().isManager) { base, manager -> base.copy(manager = manager) }
            .stateIn(viewModelScope, SharingStarted.Eagerly, own.value.copy(manager = entry.session().isManager.value))

    private val language get() = entry.settings().language.value

    init {
        viewModelScope.launch {
            entry.session().isManager.collect { manager ->
                if (manager) load() else own.value = SlipPrintersUiState()
            }
        }
    }

    /** Reads the printers and the categories, then asks each printer whether it answers. */
    suspend fun load() {
        own.update { it.copy(error = null) }
        attempt {
            entry.gateway().call { engine -> engine.getSlipPrinters() to engine.getCategories(language.code) }
        }.fold(
            onSuccess = { (list, categories) ->
                own.update { s ->
                    s.copy(stored = list, draft = list, categories = categories.map { SlipTarget(it.id, it.name) })
                }
                check()
            },
            onFailure = { fail(it) },
        )
    }

    private suspend fun check() {
        val answers = attempt { entry.gateway().call { engine -> engine.checkSlipPrinters() } }.getOrDefault(emptyList())
        own.update { s -> s.copy(connected = answers.associate { it.id to it.connected }) }
    }

    private fun edit(change: (SlipPrinters) -> SlipPrinters) {
        own.update { if (it.stored == null) it else it.copy(draft = change(it.draft), saved = false) }
    }

    /** Asks the name, then the address, of a new printer. */
    fun startAdd() {
        own.update { if (it.stored != null && it.draft.printers.size < SLIP_PRINTERS_MAX) it.copy(entry = PrinterEntry()) else it }
    }

    fun editName(id: Long) = open(id, address = false)

    fun editAddress(id: Long) = open(id, address = true)

    private fun open(
        id: Long,
        address: Boolean,
    ) {
        own.update { s ->
            val printer = s.draft.printers.firstOrNull { it.id == id } ?: return@update s
            s.copy(entry = PrinterEntry(id, address, initial = if (address) printer.address else printer.name))
        }
    }

    fun cancelEntry() = own.update { it.copy(entry = null) }

    /** The text of the open keypad. */
    fun confirmEntry(text: String) {
        val open = own.value.entry ?: return
        own.update { it.copy(entry = null) }
        when {
            open.id != null && open.address -> edit { list -> list.edited(open.id) { it.copy(address = text.trim()) } }
            open.id != null -> edit { list -> list.edited(open.id) { it.copy(name = text.trim()) } }
            open.address -> edit { it.withPrinter(open.newName, text) }
            else -> own.update { it.copy(entry = PrinterEntry(address = true, newName = text)) }
        }
    }

    /** 80 mm or 58 mm. */
    fun togglePaper(id: Long) =
        edit { list -> list.edited(id) { it.copy(paperMm = if (it.paperMm == PAPER_WIDE) PAPER_NARROW else PAPER_WIDE) } }

    /** Both languages, Chinese, the ticket language. */
    fun nextLanguage(id: Long) = edit { list -> list.edited(id) { it.copy(language = it.language.next()) } }

    fun remove(id: Long) = edit { it.withoutPrinter(id) }

    /** Opens or closes the products of a category; they are read the first time. */
    fun toggleCategory(id: Long) {
        if (own.value.openCategory == id) {
            own.update { it.copy(openCategory = null) }
            return
        }
        viewModelScope.launch {
            if (id !in own.value.products) {
                attempt { entry.gateway().call { engine -> engine.getMenuItems(id, language.code) } }.fold(
                    onSuccess = { items ->
                        own.update { s -> s.copy(products = s.products + (id to items.map { SlipTarget(it.id, it.name) })) }
                    },
                    onFailure = {
                        fail(it)
                        return@launch
                    },
                )
            }
            own.update { it.copy(openCategory = id) }
        }
    }

    fun setCategory(
        id: Long,
        printerId: Long,
    ) = edit { it.copy(categories = it.categories.withRoute(id, printerId)) }

    /** Null: the product follows its category again. */
    fun setProduct(
        id: Long,
        printerId: Long?,
    ) = edit { it.copy(products = it.products.withRoute(id, printerId)) }

    /** Saves the draft; the engine answers the stored list, which becomes the new reference. */
    fun save() {
        val draft = own.value.draft
        if (own.value.busy) return
        own.update { it.copy(error = null, busy = true) }
        viewModelScope.launch {
            attempt { entry.gateway().call { engine -> engine.setSlipPrinters(draft) } }.fold(
                onSuccess = { list ->
                    own.update { it.copy(stored = list, draft = list, saved = true, busy = false) }
                    check()
                },
                onFailure = { fail(it) },
            )
            own.update { it.copy(busy = false) }
        }
    }

    private fun fail(error: Throwable) {
        own.update { it.copy(error = entry.errors().text(error, language)) }
    }
}
