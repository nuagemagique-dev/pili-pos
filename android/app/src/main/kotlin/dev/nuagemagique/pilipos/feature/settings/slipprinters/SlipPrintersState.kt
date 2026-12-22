package dev.nuagemagique.pilipos.feature.settings.slipprinters

import uniffi.pos_ffi.SlipPrinters

/** A category or a product, as the panel lists it. */
internal data class SlipTarget(
    val id: Long,
    val name: String,
)

/** The keypad that is open: the name or the address of the printer [id], or of a new one (null). */
internal data class PrinterEntry(
    val id: Long? = null,
    /** False: the name is asked. */
    val address: Boolean = false,
    /** The name given to the new printer whose address is asked. */
    val newName: String = "",
    val initial: String = "",
)

/** Everything the manager can do in the printers panel. */
internal data class SlipPrintersCallbacks(
    val onAdd: () -> Unit = {},
    val onEditName: (id: Long) -> Unit = {},
    val onEditAddress: (id: Long) -> Unit = {},
    val onPaper: (id: Long) -> Unit = {},
    val onLanguage: (id: Long) -> Unit = {},
    val onRemove: (id: Long) -> Unit = {},
    val onEntryConfirm: (text: String) -> Unit = {},
    val onEntryCancel: () -> Unit = {},
    val onToggleCategory: (id: Long) -> Unit = {},
    val onCategory: (id: Long, printerId: Long) -> Unit = { _, _ -> },
    val onProduct: (id: Long, printerId: Long?) -> Unit = { _, _ -> },
    val onSave: () -> Unit = {},
)

/** What the printers panel shows (`SlipPrintersSettings.vue`): [stored] is what the engine holds, [draft] the edit. */
internal data class SlipPrintersUiState(
    val manager: Boolean = false,
    val stored: SlipPrinters? = null,
    val draft: SlipPrinters = NO_PRINTERS,
    val categories: List<SlipTarget> = emptyList(),
    /** The products of the categories opened so far. */
    val products: Map<Long, List<SlipTarget>> = emptyMap(),
    val openCategory: Long? = null,
    /** Whether each stored printer answers. */
    val connected: Map<Long, Boolean> = emptyMap(),
    val entry: PrinterEntry? = null,
    val saved: Boolean = false,
    val busy: Boolean = false,
    val error: String? = null,
) {
    /** The draft differs from what the engine holds. */
    val dirty: Boolean get() = stored != null && draft != stored
}

internal val NO_PRINTERS = SlipPrinters(emptyList(), emptyList(), emptyList())
