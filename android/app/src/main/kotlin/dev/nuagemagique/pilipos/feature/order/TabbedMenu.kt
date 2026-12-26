package dev.nuagemagique.pilipos.feature.order

import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color

/** The menu with the code pad closed: the category tabs, the row of the modes and the products of the selected tab. */
@Composable
internal fun ColumnScope.TabbedMenu(
    menu: MenuState,
    modes: ModeToolbarActions,
    callbacks: OrderCallbacks,
) {
    CategoryTabs(
        menu.categories,
        menu.selectedCategoryId,
        menu.language,
        callbacks.onCategory,
        showFavourites = menu.favourites.isNotEmpty(),
    )
    ModeToolbar(menu, modes)
    MenuGrid(
        items = menu.items,
        categoryColor = parseCategoryColor(menu.categories.firstOrNull { it.id == menu.selectedCategoryId }?.color),
        cartQuantities = menu.cartQuantities,
        language = menu.language,
        labelMode = menu.labelMode,
        loaded = menu.loaded,
        onAdd = callbacks.onItem,
        modifier = Modifier.weight(1f).fillMaxWidth(),
        categoryColors = favouriteTileColors(menu),
    )
}

/** The "Favoris" tab mixes products of every category: each tile keeps the colour of its own category (else null). */
@Composable
private fun favouriteTileColors(menu: MenuState): Map<Long, Color?>? =
    remember(menu.categories, menu.selectedCategoryId == FAVOURITES_TAB) {
        if (menu.selectedCategoryId == FAVOURITES_TAB) menu.categories.associate { it.id to parseCategoryColor(it.color) } else null
    }
