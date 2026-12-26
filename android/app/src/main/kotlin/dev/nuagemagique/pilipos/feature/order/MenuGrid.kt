package dev.nuagemagique.pilipos.feature.order

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.ui.components.tapScale
import dev.nuagemagique.pilipos.ui.format.ProductLabelMode
import dev.nuagemagique.pilipos.ui.format.bilingualName
import dev.nuagemagique.pilipos.ui.format.formatCents
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.MenuItem

/** Buttons per row (`repeat(5, ...)` in `MenuGrid.vue`), with or without the code pad docked below. */
internal const val GRID_COLUMNS = 5

/** Columns left beside the open code pad, so a button keeps about its width. */
internal const val GRID_COLUMNS_WITH_PAD = 4

private val ButtonMinHeight = 120.dp
private val ColorBand = 4.dp
private val PickRing = 3.dp

/** How a product button looks: its category colour, the quantity already in the cart, the code pad's ring. */
private data class ButtonLook(
    val categoryColor: Color?,
    val inCart: Int,
    val highlighted: Boolean,
    val wholeName: Boolean,
)

private const val NAME_LINES = 2

/**
 * A name written whole: the longest names of the menu ("Tokyo hot Nouilles Udon sautées au poulet croustillant") take four
 * lines of 20 sp, and the price keeps its place under them, clear of the badges at the bottom.
 */
private const val WHOLE_NAME_LINES = 4
private val WholeNameHeight = 144.dp
private val WholeNameLine = 24.sp

/** Tight lines: a name on two lines and its price stay inside [ButtonMinHeight], so no row of products is lost. */
private val NameLineHeight = 26.sp
private val SecondaryLineHeight = 23.sp
private val LabelGap = 2.dp

/**
 * The product buttons (`MenuGrid.vue`): [columns] columns (five, four beside the code pad), vertical scroll.
 * [categoryColor] is the colour of the left band of every button; [cartQuantities] gives the badge on the products
 * already in the cart. When the category has no product (and the products were read) the empty text is shown,
 * [emptyText] when given (no product for a typed code). [highlightId] rings the product OK of the code pad takes.
 * [categoryColors] gives each product its own category colour (the "Favoris" tab mixes categories); it beats
 * [categoryColor]. Test tags: `menu_grid`, `menu_empty`.
 */
@Composable
@Suppress("LongParameterList")
internal fun MenuGrid(
    items: List<MenuItem>,
    categoryColor: Color?,
    cartQuantities: Map<Long, Int>,
    language: AppLanguage,
    labelMode: ProductLabelMode,
    loaded: Boolean,
    onAdd: (MenuItem) -> Unit,
    modifier: Modifier = Modifier,
    highlightId: Long? = null,
    emptyText: String? = null,
    categoryColors: Map<Long, Color?>? = null,
    columns: Int = GRID_COLUMNS,
    /** The same products cut by category, each part under its title; null for one plain grid. */
    sections: List<MenuSection>? = null,
    /** What is shown: another one starts at its top. */
    view: Any? = null,
    /** The names are written whole, on up to four lines: beside the code pad the tiles are the only menu. */
    wholeNames: Boolean = false,
) {
    val d = PiliTheme.dimens
    val scroll = remember(view) { LazyGridState() }
    Box(modifier.testTag("menu_grid")) {
        LazyVerticalGrid(
            columns = GridCells.Fixed(columns),
            state = scroll,
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(d.spaceMd),
            horizontalArrangement = Arrangement.spacedBy(d.spaceSm),
            verticalArrangement = Arrangement.spacedBy(d.spaceSm),
        ) {
            val tile: @Composable (MenuItem) -> Unit = { item ->
                val color = categoryColors?.get(item.categoryId) ?: categoryColor
                val look = ButtonLook(color, cartQuantities[item.id] ?: 0, item.id == highlightId, wholeNames)
                MenuItemButton(item, look, language, labelMode) { onAdd(item) }
            }
            if (sections == null) {
                items(items, key = { it.id }) { tile(it) }
            } else {
                sections.forEach { section ->
                    item(key = "title_${section.category.id}", span = { GridItemSpan(maxLineSpan) }) {
                        SectionTitle(section.category, language)
                    }
                    items(section.items, key = { it.id }) { tile(it) }
                }
            }
        }
        if (loaded && items.isEmpty()) {
            Text(
                text = emptyText ?: vueText("no_items"),
                style = PiliTheme.typography.title,
                color = PiliTheme.colors.textSecondary,
                modifier = Modifier.align(Alignment.Center).testTag("menu_empty"),
            )
        }
    }
}

/**
 * One product button (`MenuItemButton.vue`): the name in the UI language with the other one underneath (or the menu
 * code when the till shows codes), the price or the open-price badge, the category colour as a band on the left and
 * the quantity already in the cart bottom right. A sold-out product is greyed with an "Épuisé" badge top right. Test
 * tags: `menu_item_<id>`, `menu_item_<id>_qty`, `menu_item_<id>_soldout`.
 */
@Composable
private fun MenuItemButton(
    item: MenuItem,
    look: ButtonLook,
    language: AppLanguage,
    labelMode: ProductLabelMode,
    onClick: () -> Unit,
) {
    val c = PiliTheme.colors
    val source = remember { MutableInteractionSource() }
    val shape = RoundedCornerShape(PiliTheme.dimens.radiusMd)
    Box(
        modifier =
            Modifier
                .fillMaxWidth()
                .heightIn(min = if (look.wholeName) WholeNameHeight else ButtonMinHeight)
                .tapScale(source)
                .clip(shape)
                .alpha(if (item.soldOut) SOLD_OUT_ALPHA else 1f)
                .background(if (item.soldOut) c.bgSurface else c.bgSecondary)
                .then(if (look.highlighted) Modifier.border(PickRing, c.selectedBg, shape) else Modifier)
                .clickable(interactionSource = source, indication = null, role = Role.Button, onClick = onClick)
                .testTag("menu_item_${item.id}"),
    ) {
        Box(Modifier.width(ColorBand).fillMaxHeight().background(look.categoryColor ?: c.border))
        ItemLabel(item, language, labelMode, look.wholeName)
        // Over a whole name the mark takes the place of the price ([ItemLabel]).
        if (item.soldOut && !look.wholeName) {
            SoldOutBadge(item.id, Modifier.align(Alignment.TopEnd).padding(PiliTheme.dimens.spaceSm))
        }
        if (item.allergens.isNotEmpty()) {
            AllergenBadges(
                codes = item.allergens,
                modifier =
                    Modifier
                        .align(Alignment.BottomStart)
                        .padding(start = ColorBand + PiliTheme.dimens.spaceSm, bottom = PiliTheme.dimens.spaceSm, end = AllergenEndGap),
            )
        }
        if (look.inCart > 0) CartBadge(item.id, look.inCart, Modifier.align(Alignment.BottomEnd))
    }
}

/** "Épuisé" on the button of a sold-out product. */
@Composable
private fun SoldOutBadge(
    id: Long,
    modifier: Modifier = Modifier,
) {
    val t = PiliTheme.typography
    Text(
        text = vueText("soldout_badge"),
        style = t.body.copy(fontSize = t.sizeSm, fontWeight = FontWeight.Bold),
        color = PiliTheme.colors.textOnAccent,
        modifier =
            modifier
                .background(PiliTheme.colors.accentWarning, RoundedCornerShape(6.dp))
                .padding(horizontal = PiliTheme.dimens.spaceSm, vertical = 2.dp)
                .testTag("menu_item_${id}_soldout"),
    )
}

/** The quantity of a product already in the cart, bottom right of its button. */
@Composable
private fun CartBadge(
    id: Long,
    quantity: Int,
    modifier: Modifier,
) {
    val c = PiliTheme.colors
    Text(
        text = quantity.toString(),
        style = PiliTheme.typography.figure.copy(fontSize = PiliTheme.typography.sizeSm, fontWeight = FontWeight.Bold),
        color = c.selectedFg,
        textAlign = TextAlign.Center,
        modifier =
            modifier
                .padding(PiliTheme.dimens.spaceSm)
                .heightIn(min = QtyBadge)
                .background(c.selectedBg, RoundedCornerShape(QtyBadge))
                .padding(horizontal = PiliTheme.dimens.spaceSm, vertical = PiliTheme.dimens.spaceXs)
                .testTag("menu_item_${id}_qty"),
    )
}

/** The centred texts of a product button: name, other language, price or open-price badge. */
@Composable
private fun ItemLabel(
    item: MenuItem,
    language: AppLanguage,
    labelMode: ProductLabelMode,
    whole: Boolean,
) {
    val c = PiliTheme.colors
    val d = PiliTheme.dimens
    val t = PiliTheme.typography
    val lines = if (whole) WHOLE_NAME_LINES else NAME_LINES
    val names = bilingualName(item, language, labelMode)
    Column(
        modifier =
            Modifier
                .fillMaxWidth()
                .heightIn(min = if (whole) WholeNameHeight else ButtonMinHeight)
                .padding(horizontal = d.spaceSm + ColorBand, vertical = d.spaceXs),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(LabelGap, Alignment.CenterVertically),
    ) {
        Text(
            text = names.primary,
            style =
                if (names.isCode) {
                    t.figure.copy(fontSize = t.sizeCode, fontWeight = t.weightBold)
                } else if (whole) {
                    t.body.copy(fontSize = t.sizeMd, lineHeight = WholeNameLine, fontWeight = t.weightBold)
                } else {
                    t.body.copy(fontSize = t.sizeLg, lineHeight = NameLineHeight, fontWeight = t.weightBold)
                },
            color = c.textPrimary,
            maxLines = lines,
            overflow = TextOverflow.Ellipsis,
            textAlign = TextAlign.Center,
        )
        names.secondary?.let {
            Text(
                text = it,
                style = t.body.copy(fontSize = t.sizeMd, lineHeight = SecondaryLineHeight),
                color = c.textSecondary,
                maxLines = lines,
                overflow = TextOverflow.Ellipsis,
                textAlign = TextAlign.Center,
            )
        }
        if (item.soldOut && whole) {
            SoldOutBadge(item.id)
        } else if (item.openPrice) {
            Text(
                text = vueText("open_price_badge"),
                style = t.body.copy(fontSize = t.sizeSm, fontWeight = t.weightBold),
                color = c.textPrimary,
                modifier = Modifier.border(1.dp, c.border, RoundedCornerShape(6.dp)).padding(horizontal = d.spaceSm),
            )
        } else {
            Text(
                text = if (item.soldByWeight) formatCents(item.priceCents) + " €/kg" else formatCents(item.priceCents),
                style = t.figure.copy(fontSize = t.sizeMd, fontWeight = t.weightBold),
                color = c.textSecondary,
            )
        }
    }
}

private val QtyBadge = 15.dp

/** A sold-out product button is greyed (`.item-btn.sold-out` of `MenuItemButton.vue`). */
private const val SOLD_OUT_ALPHA = 0.55f

/** Room kept free on the right of the allergen badges for the quantity badge. */
private val AllergenEndGap = 56.dp
