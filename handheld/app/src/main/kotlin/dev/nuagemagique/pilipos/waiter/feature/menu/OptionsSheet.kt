package dev.nuagemagique.pilipos.waiter.feature.menu

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.Remove
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.core.OptionGroup
import dev.nuagemagique.pilipos.waiter.core.OptionItem
import dev.nuagemagique.pilipos.waiter.i18n.shown
import dev.nuagemagique.pilipos.waiter.i18n.txt
import dev.nuagemagique.pilipos.waiter.ui.components.IconSquare
import dev.nuagemagique.pilipos.waiter.ui.components.MainButton
import dev.nuagemagique.pilipos.waiter.ui.components.Sheet
import dev.nuagemagique.pilipos.waiter.ui.components.SheetTitle
import dev.nuagemagique.pilipos.waiter.ui.components.SideButton
import dev.nuagemagique.pilipos.waiter.ui.format.formatEuro
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme

/** The options of a product (M3). Ajouter waits until every group has its choices. */
@Composable
fun OptionsSheet(
    picks: OptionPicks,
    onPicks: (OptionPicks) -> Unit,
    onAdd: () -> Unit,
    onDismiss: () -> Unit,
) {
    val product = picks.entry.product
    Sheet(
        title = product.names.shown(),
        onDismiss = onDismiss,
        footer = {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                SideButton(txt(R.string.hh_back), onDismiss, Modifier.weight(1f), tall = true)
                MainButton(txt(R.string.hh_options_add), onAdd, Modifier.weight(1f).testTag("options_add"), picks.isComplete)
            }
        },
    ) {
        SheetTitle(product.names.shown(), listOfNotNull(product.code, formatEuro(product.priceCents)).joinToString(" · "))
        Column(Modifier.verticalScroll(rememberScrollState()).padding(start = 16.dp, end = 16.dp, bottom = 16.dp)) {
            picks.groups.forEach { group -> Group(group, picks, onPicks) }
            QuantityRow(picks.quantity) { onPicks(picks.withQuantity(it)) }
        }
    }
}

@Composable
private fun Group(
    group: OptionGroup,
    picks: OptionPicks,
    onPicks: (OptionPicks) -> Unit,
) {
    val type = PiliTheme.typography
    val missing = picks.missingIn(group)
    Row(Modifier.fillMaxWidth().padding(top = 14.dp, bottom = 8.dp), Arrangement.SpaceBetween, Alignment.CenterVertically) {
        Text(
            group.names.shown(),
            style = type.label,
            color = PiliTheme.colors.textPrimary,
            modifier = Modifier.weight(1f, fill = false),
        )
        Text(
            if (missing > 0) txt(R.string.hh_options_missing, missing.toString()) else ruleOf(group),
            style = type.body.copy(fontSize = 14.sp, fontWeight = if (missing > 0) type.weightBold else type.weightNormal),
            color = if (missing > 0) PiliTheme.colors.accentWarning else PiliTheme.colors.textSecondary,
        )
    }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        group.options.chunked(2).forEach { pair ->
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                pair.forEach { option ->
                    OptionTile(
                        option = option,
                        count = picks.countOf(option.id),
                        repeats = group.max != 1L,
                        onTap = { onPicks(picks.tapped(group, option.id)) },
                        onLess = { onPicks(picks.oneLess(option.id)) },
                        modifier = Modifier.weight(1f),
                    )
                }
                if (pair.size == 1) Spacer(Modifier.weight(1f))
            }
        }
    }
}

/** What a group asks for, as text. */
@Composable
private fun ruleOf(group: OptionGroup): String {
    val max = group.max
    return when {
        max == null && group.min == 0L -> txt(R.string.hh_options_optional)
        max == null || group.min == max -> txt(R.string.hh_options_required, group.min.toString())
        group.min == 0L -> txt(R.string.hh_options_up_to, max.toString())
        else -> txt(R.string.hh_options_range, group.min.toString(), max.toString())
    }
}

@Composable
private fun OptionTile(
    option: OptionItem,
    count: Int,
    repeats: Boolean,
    onTap: () -> Unit,
    onLess: () -> Unit,
    modifier: Modifier,
) {
    val colors = PiliTheme.colors
    val type = PiliTheme.typography
    val chosen = count > 0
    val foreground = if (chosen) colors.selectedFg else colors.textPrimary
    Row(
        modifier
            .heightIn(min = 56.dp)
            .background(if (chosen) colors.selectedBg else colors.bgSurface, RoundedCornerShape(PiliTheme.dimens.radiusMd))
            .clickable(role = Role.Button, onClick = onTap)
            .semantics { selected = chosen }
            .testTag("option_${option.id}")
            .padding(start = 12.dp, end = if (chosen && repeats) 0.dp else 12.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(
                if (count > 1) "$count× ${option.names.shown()}" else option.names.shown(),
                style = type.body.copy(fontSize = 16.sp, lineHeight = 19.sp, fontWeight = type.weightBold),
                color = foreground,
            )
            if (option.priceCents != 0L) {
                Text(
                    "+ ${formatEuro(option.priceCents)}",
                    style = type.figure.copy(fontSize = 14.sp, lineHeight = 18.sp),
                    color = foreground,
                )
            }
        }
        if (chosen && repeats) LessKey(txt(R.string.hh_options_less, option.names.shown()), onLess)
    }
}

/** The 48 dp minus inside a chosen option, dark on Brume. */
@Composable
private fun LessKey(
    description: String,
    onClick: () -> Unit,
) {
    Icon(
        Icons.Outlined.Remove,
        contentDescription = null,
        tint = PiliTheme.colors.selectedFg,
        modifier =
            Modifier
                .clickable(role = Role.Button, onClick = onClick)
                .semantics { contentDescription = description }
                .padding(12.dp),
    )
}

@Composable
private fun QuantityRow(
    quantity: Int,
    onQuantity: (Int) -> Unit,
) {
    val type = PiliTheme.typography
    val fill = PiliTheme.colors.bgPressed
    Row(
        Modifier.fillMaxWidth().padding(top = 14.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(txt(R.string.hh_options_quantity), Modifier.weight(1f), style = type.label, color = PiliTheme.colors.textPrimary)
        IconSquare(Icons.Outlined.Remove, txt(R.string.hh_line_less), { onQuantity(quantity - 1) }, fill = fill)
        Text(
            quantity.toString(),
            modifier = Modifier.width(40.dp),
            style = type.price.copy(fontSize = 22.sp),
            color = PiliTheme.colors.textPrimary,
            textAlign = TextAlign.Center,
        )
        IconSquare(Icons.Outlined.Add, txt(R.string.hh_line_more), { onQuantity(quantity + 1) }, fill = fill)
    }
}
