package dev.nuagemagique.pilipos.feature.settings.slipprinters

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import dev.nuagemagique.pilipos.feature.settings.ActionButton
import dev.nuagemagique.pilipos.feature.settings.Panel
import dev.nuagemagique.pilipos.feature.settings.PanelText
import dev.nuagemagique.pilipos.feature.settings.PanelTitle
import dev.nuagemagique.pilipos.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.ui.components.TextKeypad
import dev.nuagemagique.pilipos.ui.components.TextKeypadSpec
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.SlipLanguage
import uniffi.pos_ffi.SlipPrinter

/**
 * The bar / kitchen printers panel of the settings screen (`SlipPrintersSettings.vue`): the printers, then, with two
 * or more, the printer of each category and the exceptions per product. Nothing here reaches the signed data. Test
 * tags: `slip_printers_section`, `slip_printers_error`, `slip_printers_empty`, `slip_printer_<id>_name`, `_address`,
 * `_paper`, `_language`, `_remove`, `_state`, `slip_category_<id>_open`, `slip_category_<id>_to_<printer>`,
 * `slip_product_<id>_follow`, `slip_product_<id>_to_<printer>`, `slip_printers_add`, `slip_printers_save`,
 * `slip_printers_saved`, and the keypad `slip_printer_entry`.
 */
@Composable
internal fun SlipPrintersSection(
    state: SlipPrintersUiState,
    callbacks: SlipPrintersCallbacks,
    modifier: Modifier = Modifier,
) {
    val colors = PiliTheme.colors
    Panel(modifier = modifier.testTag("slip_printers_section")) {
        PanelTitle(vueText("slip_printers_title"), Modifier)
        state.error?.let { Line(it, colors.accentDanger, "slip_printers_error") }
        PanelText(vueText("slip_printers_note"))
        if (state.stored != null) {
            val printers = state.draft.printers
            if (printers.isEmpty()) Line(vueText("slip_printers_empty"), colors.textSecondary, "slip_printers_empty")
            printers.forEachIndexed { index, printer ->
                PrinterRow(printer, state.connected[printer.id], callbacks)
                if (index == 0 && printers.size > 1) {
                    Line(vueText("slip_printers_default"), colors.textSecondary, "slip_printers_default")
                }
            }
            if (printers.size > 1) Routes(state, callbacks)
            Actions(state, callbacks)
        }
        state.entry?.let { EntryDialog(it, state, callbacks) }
    }
}

@Composable
private fun Line(
    text: String,
    color: Color,
    tag: String,
) = Text(text, style = PiliTheme.typography.body, color = color, modifier = Modifier.testTag(tag))

/** A printer: its name, address and paper are buttons that change them. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun PrinterRow(
    printer: SlipPrinter,
    connected: Boolean?,
    callbacks: SlipPrintersCallbacks,
) {
    val tag = "slip_printer_${printer.id}"
    val paper = vueText("slip_printers_paper")
    val remove = vueText("slip_printers_remove")
    val languageLabel = vueText("slip_printers_language")
    val language =
        when (printer.language) {
            SlipLanguage.BOTH -> vueText("slip_language_both")
            SlipLanguage.CHINESE -> vueText("slip_language_chinese")
            SlipLanguage.TICKET -> vueText("slip_language_ticket")
        }
    Column(verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceXs)) {
        FlowRow(horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm)) {
            ActionButton(printer.name, { callbacks.onEditName(printer.id) }, Modifier.testTag("${tag}_name"))
            ActionButton(printer.address, { callbacks.onEditAddress(printer.id) }, Modifier.testTag("${tag}_address"))
            ActionButton(
                "${printer.paperMm} mm",
                { callbacks.onPaper(printer.id) },
                Modifier.testTag("${tag}_paper").semantics { contentDescription = "$paper ${printer.paperMm} mm" },
            )
            ActionButton(
                language,
                { callbacks.onLanguage(printer.id) },
                Modifier.testTag("${tag}_language").semantics { contentDescription = "$languageLabel $language" },
            )
            ActionButton(
                "✕",
                { callbacks.onRemove(printer.id) },
                Modifier.testTag("${tag}_remove").semantics { contentDescription = remove },
            )
        }
        if (connected != null) {
            val colors = PiliTheme.colors
            Line(
                vueText(if (connected) "status_state_ok" else "status_state_err"),
                if (connected) colors.accentSuccess else colors.accentDanger,
                "${tag}_state",
            )
        }
    }
}

@Composable
private fun Routes(
    state: SlipPrintersUiState,
    callbacks: SlipPrintersCallbacks,
) {
    Text(
        vueText("slip_printers_routes"),
        style = PiliTheme.typography.body.copy(fontSize = PiliTheme.typography.sizeLg, fontWeight = PiliTheme.typography.weightBold),
        color = PiliTheme.colors.textPrimary,
    )
    state.categories.forEach { category ->
        val open = state.openCategory == category.id
        val tag = "slip_category_${category.id}"
        val products = state.products[category.id].orEmpty()
        val exceptions = products.count { state.draft.products.routeOf(it.id) != null }
        val count = if (exceptions > 0) " (" + vueText("slip_printers_exceptions", "n" to exceptions.toString()) + ")" else ""
        Column(verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceXs)) {
            ActionButton(
                (if (open) "▾ " else "▸ ") + category.name + count,
                { callbacks.onToggleCategory(category.id) },
                Modifier.testTag("${tag}_open"),
            )
            Choices(state.draft.printers, state.draft.categoryPrinter(category.id), tag) { callbacks.onCategory(category.id, it) }
            if (open) products.forEach { ProductRow(it, state, callbacks) }
        }
    }
}

@Composable
private fun ProductRow(
    product: SlipTarget,
    state: SlipPrintersUiState,
    callbacks: SlipPrintersCallbacks,
) {
    val tag = "slip_product_${product.id}"
    val chosen = state.draft.products.routeOf(product.id)
    Column(
        Modifier.padding(start = PiliTheme.dimens.spaceMd),
        verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceXs),
    ) {
        Text(product.name, style = PiliTheme.typography.body, color = PiliTheme.colors.textPrimary)
        Choices(
            state.draft.printers,
            chosen,
            tag,
            first = { Choice(vueText("slip_printers_follow"), chosen == null, "${tag}_follow") { callbacks.onProduct(product.id, null) } },
        ) { callbacks.onProduct(product.id, it) }
    }
}

/** One button per printer, the chosen one filled. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Choices(
    printers: List<SlipPrinter>,
    chosen: Long?,
    tag: String,
    first: @Composable () -> Unit = {},
    onPick: (Long) -> Unit,
) {
    FlowRow(
        horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm),
        verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceXs),
    ) {
        first()
        printers.forEach { p -> Choice(p.name, p.id == chosen, "${tag}_to_${p.id}") { onPick(p.id) } }
    }
}

@Composable
private fun Choice(
    text: String,
    active: Boolean,
    tag: String,
    onClick: () -> Unit,
) = ActionButton(
    text = text,
    onClick = onClick,
    modifier = Modifier.testTag(tag).semantics { selected = active },
    variant = if (active) PiliButtonVariant.Primary else PiliButtonVariant.Secondary,
)

@Composable
private fun Actions(
    state: SlipPrintersUiState,
    callbacks: SlipPrintersCallbacks,
) {
    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceMd),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        ActionButton(
            text = vueText("slip_printers_add"),
            onClick = callbacks.onAdd,
            enabled = state.draft.printers.size < SLIP_PRINTERS_MAX,
            modifier = Modifier.testTag("slip_printers_add"),
        )
        ActionButton(
            text = vueText("quick_notes_save"),
            onClick = callbacks.onSave,
            enabled = !state.busy && state.dirty,
            variant = PiliButtonVariant.Primary,
            modifier = Modifier.testTag("slip_printers_save"),
        )
        if (state.saved && !state.dirty) {
            Line(vueText("slip_printers_saved"), PiliTheme.colors.accentSuccess, "slip_printers_saved")
        }
    }
}

/** The name or the address on the in-app keypad; "Valider" waits for a text the rules accept. */
@Composable
private fun EntryDialog(
    entry: PrinterEntry,
    state: SlipPrintersUiState,
    callbacks: SlipPrintersCallbacks,
) {
    // A new dialog for each question: the address does not start with the name just typed.
    androidx.compose.runtime.key(entry) {
        TextKeypad(
            spec =
                TextKeypadSpec(
                    tag = "slip_printer_entry",
                    title = vueText(if (entry.address) "slip_printers_address" else "slip_printers_name"),
                    initial = entry.initial,
                    maxLen = if (entry.address) PRINTER_ADDRESS_MAX else PRINTER_NAME_MAX,
                    symbols = if (entry.address) listOf(".", ":", "-") else listOf("é", "è", "à", "-", "'"),
                    space = !entry.address,
                    caseToggle = true,
                    valid = { if (entry.address) printerAddressOk(it) else state.draft.nameOk(it, entry.id) },
                ),
            onConfirm = callbacks.onEntryConfirm,
            onCancel = callbacks.onEntryCancel,
            modifier = Modifier.fillMaxSize(),
        )
    }
}
