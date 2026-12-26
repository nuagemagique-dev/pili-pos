package dev.nuagemagique.pilipos.feature.order

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Apps
import androidx.compose.material.icons.filled.Block
import androidx.compose.material.icons.filled.CardGiftcard
import androidx.compose.material.icons.filled.NoFood
import androidx.compose.material.icons.filled.PlaylistRemove
import androidx.compose.material.icons.filled.Star
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.intl.LocaleList
import androidx.compose.ui.text.style.Hyphens
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.ui.components.tapScale
import dev.nuagemagique.pilipos.ui.format.bilingualCategoryName
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.Category

/** Tiles of a category in "Toute la carte": as many a row as products beside the pad. */
private val TileMinHeight = 140.dp
private val TileStripe = 6.dp
private val TileNameLine = 28.sp
private const val TILE_NAME_LINES = 2
private val TitleBarWidth = 6.dp
private val TitleBarHeight = 28.dp

/**
 * The middle of the order screen while the code pad is open (owner's choice, 2026-12-26): one row of buttons, then the
 * favourites, the products of the typed letter (a title per category when it covers several) or "Toute la carte", the
 * categories as large tiles. The letters of the pad stand for the tabs, which are not drawn.
 */
@Composable
internal fun ColumnScope.PadCentre(
    menu: MenuState,
    actions: ModeToolbarActions,
    onView: (Long) -> Unit,
    onItem: (uniffi.pos_ffi.MenuItem) -> Unit,
) {
    PadToolbar(menu, actions, onView)
    val pad = menu.codePad
    // A code that finds nothing is said once, under the field near the finger: the view stays.
    val results = pad.results?.takeIf { it.isNotEmpty() }
    if (results == null && menu.selectedCategoryId == WHOLE_MENU_TAB) {
        CategoryTiles(menu, onView, Modifier.weight(1f).fillMaxWidth())
        return
    }
    val sections =
        remember(results, pad.name, menu.categories) {
            if (results != null && pad.name == null) resultSections(results, menu.categories) else null
        }
    val open = if (results == null) menu.categories.firstOrNull { it.id == menu.selectedCategoryId } else null
    if (open != null) SectionTitle(open, menu.language, Modifier.padding(horizontal = PiliTheme.dimens.spaceMd))
    MenuGrid(
        items = results ?: menu.items,
        categoryColor = null,
        cartQuantities = menu.cartQuantities,
        language = menu.language,
        labelMode = menu.labelMode,
        loaded = menu.loaded,
        onAdd = onItem,
        modifier = Modifier.weight(1f).fillMaxWidth(),
        highlightId = pad.pick?.id,
        categoryColors = remember(menu.categories) { menu.categories.associate { it.id to parseCategoryColor(it.color) } },
        columns = GRID_COLUMNS_WITH_PAD,
        sections = sections,
        // Each view starts at its top: the scroll of the one before is not the next one's.
        view = if (results != null) pad.name ?: pad.text else menu.selectedCategoryId,
        wholeNames = true,
    )
}

/**
 * The one row above the products: "Favoris" (while there are some) and "Toute la carte" on the left, "Bon cadeau",
 * "Allergènes" and "Épuisé" on the right. The hint of the mode that is on, with the list of the sold-out products, opens
 * in a strip under it. Test tags: `pad_toolbar`, `tab_favourites`, `tab_whole_menu` and those of [ModeToolbar].
 */
@Composable
private fun PadToolbar(
    menu: MenuState,
    actions: ModeToolbarActions,
    onView: (Long) -> Unit,
) {
    val d = PiliTheme.dimens
    val searching = !menu.codePad.results.isNullOrEmpty()
    val favourites = menu.selectedCategoryId == FAVOURITES_TAB
    Column(Modifier.fillMaxWidth().padding(start = d.spaceMd, end = d.spaceMd, top = d.spaceMd)) {
        Row(
            modifier = Modifier.fillMaxWidth().testTag("pad_toolbar"),
            horizontalArrangement = Arrangement.spacedBy(d.spaceSm),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (menu.favourites.isNotEmpty()) {
                ModeButton(Icons.Filled.Star, vueText("favourites_tab"), favourites && !searching, "tab_favourites", Role.Tab) {
                    onView(FAVOURITES_TAB)
                }
            }
            // Selected over the dishes of one category too: a tap goes back to the tiles.
            ModeButton(Icons.Filled.Apps, uiText(R.string.ui_order_whole_menu), !favourites && !searching, "tab_whole_menu", Role.Tab) {
                onView(WHOLE_MENU_TAB)
            }
            Spacer(Modifier.weight(1f))
            if (menu.giftVouchersEnabled) {
                ModeButton(Icons.Filled.CardGiftcard, vueText("gv_sell_button"), false, "gift_voucher_sell", Role.Button) {
                    actions.onSellVoucher()
                }
            }
            ModeButton(Icons.Filled.NoFood, vueText("allergens_mode"), menu.allergenMode, "allergen_mode", Role.Switch) {
                actions.onAllergenMode()
            }
            if (menu.canSoldOut) {
                ModeButton(Icons.Filled.Block, vueText("soldout_mode"), menu.soldOutMode, "soldout_mode", Role.Switch, warn = true) {
                    actions.onSoldOutMode()
                }
            }
        }
        if (menu.soldOutMode || menu.allergenMode) {
            Row(
                modifier = Modifier.fillMaxWidth().padding(top = d.spaceSm).testTag("pad_mode_strip"),
                horizontalArrangement = Arrangement.spacedBy(d.spaceSm),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                ModeHint(menu, Modifier.weight(1f))
                if (menu.soldOutMode) {
                    val label = vueText("soldout_list_button", "n" to menu.soldOut.size)
                    ModeButton(Icons.Filled.PlaylistRemove, label, false, "soldout_list_button", Role.Button) { actions.onSoldOutList() }
                }
            }
        }
        if (menu.allergenMode) AllergenLegend(menu, Modifier.padding(top = d.spaceSm))
    }
}

/** The name of a category over its products, after a bar of its colour. Test tag: `category_title_<id>`. */
@Composable
internal fun SectionTitle(
    category: Category,
    language: AppLanguage,
    modifier: Modifier = Modifier,
) {
    val t = PiliTheme.typography
    val names = bilingualCategoryName(category.name, category.nameFr, category.nameZh, language)
    Row(
        modifier = modifier.fillMaxWidth().padding(top = PiliTheme.dimens.spaceSm).testTag("category_title_${category.id}"),
        horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val bar = parseCategoryColor(category.color) ?: PiliTheme.colors.border
        Box(Modifier.width(TitleBarWidth).height(TitleBarHeight).background(bar, RoundedCornerShape(TitleBarWidth / 2)))
        Text(names.primary, style = t.body.copy(fontSize = t.sizeLg, fontWeight = t.weightBold), color = PiliTheme.colors.textPrimary)
        names.secondary?.let { Text(it, style = t.body.copy(fontSize = t.sizeSm), color = PiliTheme.colors.textSecondary) }
    }
}

/** "Toute la carte": every category as a large tile, one without a code included. Test tag: `category_tiles`. */
@Composable
private fun CategoryTiles(
    menu: MenuState,
    onView: (Long) -> Unit,
    modifier: Modifier,
) {
    val d = PiliTheme.dimens
    Box(modifier.testTag("category_tiles")) {
        LazyVerticalGrid(
            columns = GridCells.Fixed(GRID_COLUMNS_WITH_PAD),
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(d.spaceMd),
            horizontalArrangement = Arrangement.spacedBy(d.spaceSm),
            verticalArrangement = Arrangement.spacedBy(d.spaceSm),
        ) {
            items(menu.categories, key = { it.id }) { category ->
                val summary = remember(menu.codePad.items, category.id) { categorySummary(menu.codePad.items, category.id) }
                CategoryTile(category, summary.takeIf { menu.codePad.items.isNotEmpty() }, menu.language) { onView(category.id) }
            }
        }
        if (menu.loaded && menu.categories.isEmpty()) {
            Text(
                text = vueText("no_items"),
                style = PiliTheme.typography.title,
                color = PiliTheme.colors.textSecondary,
                modifier = Modifier.align(Alignment.Center).testTag("menu_empty"),
            )
        }
    }
}

/** One category: its colour on top, its name, its code letter and how many products it has. Test tag: `category_<id>`. */
@Composable
private fun CategoryTile(
    category: Category,
    summary: CategorySummary?,
    language: AppLanguage,
    onClick: () -> Unit,
) {
    val c = PiliTheme.colors
    val d = PiliTheme.dimens
    val t = PiliTheme.typography
    val source = remember { MutableInteractionSource() }
    val names = bilingualCategoryName(category.name, category.nameFr, category.nameZh, language)
    val hyphens = if (names.primary.trim().contains(' ')) Hyphens.None else Hyphens.Auto
    Box(
        modifier =
            Modifier
                .fillMaxWidth()
                .heightIn(min = TileMinHeight)
                .tapScale(source)
                .clip(RoundedCornerShape(d.radiusMd))
                .background(c.bgSecondary)
                .clickable(interactionSource = source, indication = null, role = Role.Button, onClick = onClick)
                .testTag("category_${category.id}"),
    ) {
        Box(Modifier.fillMaxWidth().height(TileStripe).background(parseCategoryColor(category.color) ?: c.border))
        Column(
            modifier =
                Modifier
                    .align(Alignment.Center)
                    .fillMaxWidth()
                    .padding(top = TileStripe + d.spaceSm, bottom = d.spaceSm, start = d.spaceSm, end = d.spaceSm),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text(
                text = names.primary,
                style =
                    t.body.copy(
                        fontSize = t.sizeCode,
                        lineHeight = TileNameLine,
                        fontWeight = t.weightBold,
                        localeList = LocaleList("fr"),
                        hyphens = hyphens,
                    ),
                color = c.textPrimary,
                maxLines = TILE_NAME_LINES,
                overflow = TextOverflow.Ellipsis,
                textAlign = TextAlign.Center,
            )
            names.secondary?.let {
                Text(it, style = t.body.copy(fontSize = t.sizeSm), color = c.textSecondary, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            if (summary != null) {
                Text(
                    text = listOfNotNull(summary.letter, dishCount(summary.dishes)).joinToString(" · "),
                    style = t.body.copy(fontSize = t.sizeMd, fontWeight = t.weightBold),
                    color = c.textSecondary,
                    modifier = Modifier.padding(top = d.spaceXs),
                )
            }
        }
    }
}

@Composable
private fun dishCount(dishes: Int): String =
    if (dishes == 1) uiText(R.string.ui_order_dish_one) else uiText(R.string.ui_order_dishes, "n" to dishes)
