package dev.nuagemagique.pilipos.feature.order

import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Remove
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.ui.components.GIFT_VOUCHER_DEPARTMENT
import dev.nuagemagique.pilipos.ui.components.PiliButton
import dev.nuagemagique.pilipos.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.ui.components.PiliDialog
import dev.nuagemagique.pilipos.ui.format.ProductLabelMode
import dev.nuagemagique.pilipos.ui.format.bilingualName
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.CartLine
import uniffi.pos_ffi.MenuItem
import uniffi.pos_ffi.VatCode

private val DialogWidth = 760.dp
private val ListMaxHeight = 620.dp
private val QuantityWidth = 56.dp
private val RowMinHeight = 64.dp

/** The most units of one product a round takes. */
private const val ROUND_MAX = 99

/** Why a product the table already got cannot be ordered again now. */
internal enum class RoundBlock(
    @param:StringRes val label: Int,
) {
    SOLD_OUT(R.string.soldout_badge),
    OFF_MENU(R.string.ui_order_round_off_menu),
}

/**
 * One product the table already got: a [line] to order again like, how many went out ([sent]), a drink or not. [item] is
 * null and [block] says why when it cannot be ordered again: the row stays in sight but takes no quantity.
 */
internal data class RoundRow(
    val item: MenuItem?,
    val line: CartLine,
    val sent: Int,
    val drink: Boolean,
    val block: RoundBlock? = null,
)

private fun CartLine.sentUnits(): Int = quantity - unsentQuantity.coerceAtLeast(0L).toInt()

/** The kitchen or the bar got units of [line] and the till can order them again: not weighed, not a voucher, not online. */
internal fun canRepeat(line: CartLine): Boolean =
    line.sentUnits() > 0 &&
        line.weightGrams == null &&
        line.bowlLineId == null &&
        line.departmentId != GIFT_VOUCHER_DEPARTMENT &&
        !line.online

/**
 * What the table can order again of [lines]: the units sent, the same product with the same options and price added up,
 * the drinks (VAT A) first. A product that is sold out or off the menu stays, blocked ([RoundRow.block]); one sold by
 * weight now is left out, the scale orders it.
 */
internal fun roundRows(
    lines: List<CartLine>,
    menu: List<MenuItem>,
): List<RoundRow> {
    val known = menu.filter { it.active }.associateBy { it.id }
    return lines
        .filter { canRepeat(it) && known[it.menuItemId]?.soldByWeight != true }
        .groupBy { line ->
            val typed = known[line.menuItemId]?.openPrice == true
            Triple(line.menuItemId, lineOptionIds(line.modifiersJson).sorted(), line.unitPriceCents.takeIf { typed })
        }.map { (_, same) ->
            val line = same.first()
            val item = known[line.menuItemId]
            val block =
                when {
                    item == null -> RoundBlock.OFF_MENU
                    item.soldOut -> RoundBlock.SOLD_OUT
                    else -> null
                }
            RoundRow(item, line, same.sumOf { it.sentUnits() }, drink = line.vatCode == VatCode.A, block = block)
        }.sortedByDescending { it.drink }
}

/**
 * "Remettre une tournée": the products the table already got, the drinks set to what they were, the rest to zero. The
 * button adds what is picked to the cart; nothing goes to the bar before "Envoyer en cuisine".
 * A product that cannot be ordered again shows why instead of its quantity.
 * Test tags: `round_dialog`, `round_row_<n>`, `round_blocked_<n>`, `round_qty_<n>`, `round_minus_<n>`, `round_plus_<n>`, `round_confirm`,
 * `round_cancel`.
 */
@Composable
internal fun RoundDialog(
    rows: List<RoundRow>,
    language: AppLanguage,
    onConfirm: (List<Int>) -> Unit,
    onCancel: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val d = PiliTheme.dimens
    val picked =
        remember(rows) {
            mutableStateListOf<Int>().apply { addAll(rows.map { if (it.drink && it.block == null) it.sent else 0 }) }
        }
    val total = picked.sum()
    PiliDialog(
        title = uiText(R.string.ui_order_round),
        onDismissRequest = onCancel,
        maxWidth = DialogWidth,
        modifier = modifier.testTag("round_dialog"),
        actions = {
            PiliButton(vueText("back"), onCancel, Modifier.testTag("round_cancel"), PiliButtonVariant.Secondary)
            PiliButton(
                text = uiText(R.string.ui_order_round_add, "n" to total),
                onClick = { onConfirm(picked.toList()) },
                enabled = total > 0,
                modifier = Modifier.testTag("round_confirm"),
            )
        },
    ) {
        Column(
            Modifier.fillMaxWidth().heightIn(max = ListMaxHeight).verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(d.spaceSm),
        ) {
            rows.forEachIndexed { index, row -> RoundLine(index, row, language, picked[index]) { picked[index] = it } }
        }
    }
}

@Composable
private fun RoundLine(
    index: Int,
    row: RoundRow,
    language: AppLanguage,
    quantity: Int,
    onQuantity: (Int) -> Unit,
) {
    val c = PiliTheme.colors
    val d = PiliTheme.dimens
    val t = PiliTheme.typography
    Row(
        modifier =
            Modifier
                .fillMaxWidth()
                .heightIn(min = RowMinHeight)
                .background(c.bgSurface, RoundedCornerShape(d.radiusMd))
                .padding(horizontal = d.spaceMd, vertical = d.spaceXs)
                .testTag("round_row_$index"),
        horizontalArrangement = Arrangement.spacedBy(d.spaceSm),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            val name = bilingualName(row.line, language, ProductLabelMode.NAME).primary
            Text(
                name,
                style = t.body.copy(fontSize = t.sizeLg, fontWeight = t.weightBold),
                color = if (quantity > 0) c.textPrimary else c.textSecondary,
            )
            val options = optionsNotInName(row.line.modifiersJson, name).joinToString(" · ")
            if (options.isNotEmpty()) Text(options, style = t.body.copy(fontSize = t.sizeSm), color = c.accentWarning)
        }
        if (row.block != null) {
            Text(
                uiText(row.block.label),
                style = t.body.copy(fontSize = t.sizeMd, fontWeight = t.weightBold),
                color = c.accentWarning,
                modifier = Modifier.padding(horizontal = d.spaceMd).testTag("round_blocked_$index"),
            )
            return@Row
        }
        LineControl(Icons.Filled.Remove, vueText("qty_less"), quantity > 0, Modifier.testTag("round_minus_$index")) {
            onQuantity(quantity - 1)
        }
        Text(
            text = "$quantity",
            style = t.figure.copy(fontSize = t.sizeLg, fontWeight = t.weightBold),
            color = if (quantity > 0) c.textPrimary else c.textSecondary,
            textAlign = TextAlign.Center,
            modifier = Modifier.width(QuantityWidth).testTag("round_qty_$index"),
        )
        LineControl(Icons.Filled.Add, vueText("qty_more"), quantity < ROUND_MAX, Modifier.testTag("round_plus_$index")) {
            onQuantity(quantity + 1)
        }
    }
}
