@file:OptIn(ExperimentalLayoutApi::class)

package dev.nuagemagique.pilipos.feature.webshop

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.ui.format.BilingualName
import dev.nuagemagique.pilipos.ui.format.ProductLabelMode
import dev.nuagemagique.pilipos.ui.format.bilingualName
import dev.nuagemagique.pilipos.ui.text.LocalUiLanguage
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.WebshopOption
import uniffi.pos_ffi.WebshopOrderItem
import uniffi.pos_ffi.WebshopOrderSummary

private val ItemTextSize = 26.sp

/**
 * The items of a card, as the kitchen reads them. A long order is folded so that its buttons stay on the screen; one
 * button shows the rest and calls [onFold]. Test tags: [tag] followed by `_item_<place>` and `_items_toggle`.
 */
@Composable
internal fun CardItems(
    order: WebshopOrderSummary,
    onFold: () -> Unit,
    tag: String,
) {
    val language = LocalUiLanguage.current
    var expanded by rememberSaveable(order.id) { mutableStateOf(false) }
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        WebshopRules.visibleItems(order, expanded).forEach { (index, item) ->
            ItemRow(item, language, Modifier.testTag("${tag}_item_$index"))
        }
        if (WebshopRules.canFold(order)) {
            WebshopButton(
                text = if (expanded) vueText("webshop_items_less") else vueText("webshop_items_more", "count" to order.items.size),
                onClick = {
                    expanded = !expanded
                    onFold()
                },
                variant = PiliButtonVariant.Outline,
                modifier = Modifier.fillMaxWidth().testTag("${tag}_items_toggle"),
            )
        }
    }
}

@Composable
private fun ItemRow(
    item: WebshopOrderItem,
    language: AppLanguage,
    modifier: Modifier,
) {
    val c = PiliTheme.colors
    val t = PiliTheme.typography
    val name = bilingualName(item.productName, item.productName, item.productNameZh, null, language, ProductLabelMode.NAME)
    val detail = t.body.copy(fontSize = t.sizePrice, fontWeight = t.weightBold)
    Row(
        modifier = modifier.fillMaxWidth().semantics(mergeDescendants = true) {},
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        // On one baseline: the Chinese lines are taller than the digits.
        Text("${item.quantity}×", Modifier.alignByBaseline(), style = t.price.copy(fontSize = ItemTextSize), color = c.textPrimary)
        Column(Modifier.weight(1f).alignByBaseline(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            ItemNames(name, language == AppLanguage.ZH)
            if (item.options.isNotEmpty()) Text(optionsText(item.options, language), style = detail, color = c.textPrimary)
            item.customerNotes?.takeIf { it.isNotBlank() }?.let { Text("“$it”", style = detail, color = c.accentWarning) }
        }
    }
}

/** [options] on one line; one the customer took out says so, in red: read as an ordered one it can hurt someone. */
@Composable
private fun optionsText(
    options: List<WebshopOption>,
    language: AppLanguage,
): AnnotatedString {
    val without = SpanStyle(color = PiliTheme.colors.accentDanger)
    return buildAnnotatedString {
        options.forEachIndexed { index, option ->
            if (index > 0) append(" · ")
            val name = WebshopRules.optionName(option, language)
            when {
                option.removed -> withStyle(without) { append(vueText("webshop_option_removed", "name" to name)) }
                option.quantity > 1 -> append("${option.quantity}× $name")
                else -> append(name)
            }
        }
    }
}

/** The name of an item and, beside it, its second line when the name rule gives one; the Chinese one in its own family. */
@Composable
private fun ItemNames(
    name: BilingualName,
    uiIsZh: Boolean,
) {
    val c = PiliTheme.colors
    val t = PiliTheme.typography
    FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp), itemVerticalAlignment = Alignment.CenterVertically) {
        Text(
            text = name.primary,
            style = t.body.copy(fontSize = ItemTextSize, fontWeight = t.weightBold).family(uiIsZh),
            color = c.textPrimary,
        )
        name.secondary?.let { Text(it, style = t.body.copy(fontSize = t.sizePrice).family(!uiIsZh), color = c.textSecondary) }
    }
}

@Composable
private fun TextStyle.family(zh: Boolean): TextStyle = if (zh) copy(fontFamily = PiliTheme.typography.familyZh) else this
