package dev.nuagemagique.pilipos.feature.order

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.ui.components.GIFT_VOUCHER_DEPARTMENT
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.CartLine
import uniffi.pos_ffi.MenuItem
import uniffi.pos_ffi.VatCode

private val ChipHeight = 56.dp
private val ChipBorder = 1.dp
private const val FULL_ALPHA = 0.4f

/** A line the kitchen did not get any unit of: its note still goes out with it, without a slip of its own. */
internal fun takesQuickNotes(
    line: CartLine,
    noKitchen: Set<Long>,
): Boolean =
    line.unsentQuantity >= line.quantity &&
        line.departmentId != GIFT_VOUCHER_DEPARTMENT &&
        line.bowlLineId == null &&
        line.menuItemId !in noKitchen

/**
 * The products the quick notes are not proposed for: those the menu does not send to the kitchen (their note would print
 * nowhere) and those taxed as drinks on the premises (code A). A dish eaten on the premises never has code A, and the
 * code of the product is read, not the one of the line: a drink taken away has code C, like a dish.
 */
internal fun noKitchenIds(menu: List<MenuItem>): Set<Long> =
    menu.filter { !it.kitchenPrinter || it.vatCode == VatCode.A }.mapTo(mutableSetOf()) { it.id }

/**
 * The usual notes of the selected cart line, one tap each: a filled chip is on the line and a tap takes it off. A chip
 * that does not fit in the note any more is faded. Test tags: `cart_line_<id>_quick_<n>`.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun QuickNoteChips(
    line: CartLine,
    notes: List<String>,
    actions: OrderCartActions,
) {
    if (notes.isEmpty()) return
    val c = PiliTheme.colors
    val d = PiliTheme.dimens
    val t = PiliTheme.typography
    val note = line.kitchenNote.orEmpty()
    val shape = RoundedCornerShape(ChipHeight / 2)
    FlowRow(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(d.spaceSm),
        verticalArrangement = Arrangement.spacedBy(d.spaceSm),
    ) {
        notes.forEachIndexed { index, chip ->
            val on = noteHasChip(note, chip)
            val fits = toggledQuickNote(note, chip) != null
            Box(
                modifier =
                    Modifier
                        .defaultMinSize(minHeight = ChipHeight)
                        .alpha(if (fits) 1f else FULL_ALPHA)
                        .background(if (on) c.selectedBg else c.bgPrimary, shape)
                        .border(ChipBorder, if (on) c.selectedBg else c.textSecondary, shape)
                        .clickable(enabled = fits, role = Role.Checkbox) { actions.onQuickNote(line.id, chip) }
                        .semantics { selected = on }
                        .padding(horizontal = d.spaceMd)
                        .testTag("cart_line_${line.id}_quick_$index"),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    quickNoteLabel(chip),
                    style = t.body.copy(fontSize = t.sizeSm, fontWeight = t.weightBold),
                    color = if (on) c.selectedFg else c.textPrimary,
                )
            }
        }
    }
}
