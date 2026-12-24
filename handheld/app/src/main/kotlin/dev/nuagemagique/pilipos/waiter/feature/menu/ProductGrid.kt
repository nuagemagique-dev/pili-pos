package dev.nuagemagique.pilipos.waiter.feature.menu

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.core.DraftView
import dev.nuagemagique.pilipos.waiter.core.MenuCategory
import dev.nuagemagique.pilipos.waiter.data.MenuEntry
import dev.nuagemagique.pilipos.waiter.feature.tables.Tag
import dev.nuagemagique.pilipos.waiter.feature.tables.TagTone
import dev.nuagemagique.pilipos.waiter.i18n.shown
import dev.nuagemagique.pilipos.waiter.i18n.txt
import dev.nuagemagique.pilipos.waiter.ui.components.tapScale
import dev.nuagemagique.pilipos.waiter.ui.format.formatEuro
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme

internal val ProductHeight = 80.dp

/** Width of the colour stripe of a category. Decoration: the name says the same. */
internal val StripeWidth = 5.dp

private const val HEX = 16
private const val RGB_DIGITS = 6
private const val OPAQUE = 0xFF000000L

/** The colour the till gave to a category, `#RRGGBB`; grey when it has none. */
@Composable
internal fun stripeColor(category: MenuCategory): Color {
    val digits = category.color?.removePrefix("#")?.takeIf { it.length == RGB_DIGITS }
    return digits?.toLongOrNull(HEX)?.let { Color(it or OPAQUE) } ?: PiliTheme.colors.bgPressed
}

/** Products in two columns; a tap adds one. */
@Composable
internal fun ProductGrid(
    entries: List<MenuEntry>,
    draft: DraftView?,
    onProduct: (MenuEntry) -> Unit,
    modifier: Modifier = Modifier,
) {
    val quantities =
        draft
            ?.lines
            .orEmpty()
            .groupBy { it.productId }
            .mapValues { (_, lines) -> lines.sumOf { it.quantity } }
    LazyVerticalGrid(
        columns = GridCells.Fixed(2),
        modifier = modifier.testTag("products"),
        contentPadding = PaddingValues(8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        items(entries, key = { it.product.id }) { entry ->
            ProductTile(entry, quantities[entry.product.id] ?: 0, { onProduct(entry) })
        }
    }
}

@Composable
private fun ProductTile(
    entry: MenuEntry,
    quantity: Int,
    onClick: () -> Unit,
) {
    val colors = PiliTheme.colors
    val type = PiliTheme.typography
    val product = entry.product
    val source = remember { MutableInteractionSource() }
    Box(
        Modifier
            .fillMaxWidth()
            .height(ProductHeight)
            .tapScale(source)
            .clip(RoundedCornerShape(PiliTheme.dimens.radiusMd))
            .background(if (product.soldOut) colors.bgSurface else colors.bgSecondary)
            .clickable(source, indication = null, role = Role.Button, onClick = onClick)
            .testTag("product_${product.id}"),
    ) {
        Box(Modifier.width(StripeWidth).fillMaxHeight().background(stripeColor(entry.category)))
        Column(
            Modifier.fillMaxSize().padding(start = 14.dp, top = 8.dp, end = 8.dp, bottom = 6.dp),
            verticalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(
                product.names.shown(),
                modifier = Modifier.padding(end = if (quantity > 0) 26.dp else 2.dp),
                style = type.body.copy(fontSize = 16.sp, lineHeight = 19.sp, fontWeight = type.weightBold),
                color = if (product.soldOut) colors.textSecondary else colors.textPrimary,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            ProductFoot(entry)
        }
        if (quantity > 0) QuantityBadge(quantity, Modifier.align(Alignment.TopEnd).padding(6.dp))
    }
}

@Composable
private fun ProductFoot(entry: MenuEntry) {
    val type = PiliTheme.typography
    val figure = type.figure.copy(fontSize = 14.sp, lineHeight = 20.sp)
    Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween, Alignment.CenterVertically) {
        Text(
            entry.product.code.orEmpty(),
            style = figure,
            color = PiliTheme.colors.textSecondary,
            maxLines = 1,
            modifier = Modifier.weight(1f, fill = false),
        )
        if (entry.product.soldOut) {
            Tag(txt(R.string.hh_menu_sold_out), TagTone.WARNING)
        } else {
            Text(
                formatEuro(entry.product.priceCents),
                style = figure.copy(fontWeight = type.weightBold),
                color = PiliTheme.colors.textPrimary,
                maxLines = 1,
                softWrap = false,
            )
        }
    }
}

@Composable
private fun QuantityBadge(
    quantity: Int,
    modifier: Modifier,
) {
    val colors = PiliTheme.colors
    Box(
        modifier
            .height(26.dp)
            .widthIn(min = 26.dp)
            .background(colors.selectedBg, RoundedCornerShape(13.dp))
            .padding(horizontal = 6.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(quantity.toString(), style = PiliTheme.typography.price.copy(fontSize = 15.sp, lineHeight = 18.sp), color = colors.selectedFg)
    }
}
