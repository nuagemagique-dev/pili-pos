package dev.nuagemagique.pilipos.waiter.feature.menu

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.core.DraftState
import dev.nuagemagique.pilipos.waiter.core.MenuCategory
import dev.nuagemagique.pilipos.waiter.data.MenuEntry
import dev.nuagemagique.pilipos.waiter.data.MenuState
import dev.nuagemagique.pilipos.waiter.data.TableState
import dev.nuagemagique.pilipos.waiter.i18n.errorText
import dev.nuagemagique.pilipos.waiter.i18n.shown
import dev.nuagemagique.pilipos.waiter.i18n.txt
import dev.nuagemagique.pilipos.waiter.ui.components.ButtonText
import dev.nuagemagique.pilipos.waiter.ui.components.CenterState
import dev.nuagemagique.pilipos.waiter.ui.components.CenterText
import dev.nuagemagique.pilipos.waiter.ui.components.Hairline
import dev.nuagemagique.pilipos.waiter.ui.components.IconSquare
import dev.nuagemagique.pilipos.waiter.ui.components.Lead
import dev.nuagemagique.pilipos.waiter.ui.components.MainButton
import dev.nuagemagique.pilipos.waiter.ui.components.MainButtonHeight
import dev.nuagemagique.pilipos.waiter.ui.components.PiliButton
import dev.nuagemagique.pilipos.waiter.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.waiter.ui.components.Screen
import dev.nuagemagique.pilipos.waiter.ui.components.Shell
import dev.nuagemagique.pilipos.waiter.ui.components.SideButton
import dev.nuagemagique.pilipos.waiter.ui.components.Skeleton
import dev.nuagemagique.pilipos.waiter.ui.components.WaiterHeader
import dev.nuagemagique.pilipos.waiter.ui.format.clockOf
import dev.nuagemagique.pilipos.waiter.ui.format.formatEuro
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme
import java.time.Instant

private const val GREY_ROWS = 6

/** What the menu screen can ask for. */
@Suppress("LongParameterList")
class MenuActions(
    val onBack: () -> Unit = {},
    val onOrder: () -> Unit = {},
    val onSearch: () -> Unit = {},
    val onCategory: (Long) -> Unit = {},
    val onProduct: (MenuEntry) -> Unit = {},
    val onQuantity: (String, Int) -> Unit = { _, _ -> },
    val onNote: (String) -> Unit = {},
    val onRetry: () -> Unit = {},
)

/** The menu of a table (M1): a tap adds, the strip shows the last line, Vérifier opens the order. */
@Composable
fun MenuScreen(
    shell: Shell,
    menu: MenuState,
    order: TableState,
    category: Long?,
    actions: MenuActions,
) {
    Screen(
        shell = shell,
        header = {
            WaiterHeader(
                txt(R.string.hh_table, order.label),
                subtitle = txt(R.string.hh_menu_title),
                lead = Lead.BACK,
                onBack = actions.onBack,
                light = shell.light,
                initial = shell.initial,
                onAccount = shell.onAccount,
            ) { IconSquare(Icons.Outlined.Search, txt(R.string.hh_menu_search), actions.onSearch, Modifier.testTag("search")) }
        },
        footer = { MenuFooter(order, actions) },
    ) {
        val categories = menu.menu?.categories
        when {
            categories == null && menu.error != null -> MenuError(txt(errorText(menu.error)), actions.onRetry, Modifier.weight(1f))
            categories == null -> GreyMenu(Modifier.weight(1f))
            else -> MenuBody(menu, order, categories, category, actions, Modifier.weight(1f))
        }
        LastTouched(order, actions)
    }
}

@Composable
private fun MenuBody(
    menu: MenuState,
    order: TableState,
    categories: List<MenuCategory>,
    category: Long?,
    actions: MenuActions,
    modifier: Modifier,
) {
    val open = categories.firstOrNull { it.id == category } ?: categories.firstOrNull()
    Column(modifier) {
        if (menu.menu?.stale == true) StaleMenu(menu.loadedAt)
        Row(Modifier.weight(1f)) {
            CategoryRail(categories, open?.id, actions.onCategory)
            val entries = open?.products?.map { MenuEntry(it, open) }.orEmpty()
            if (entries.isEmpty()) {
                Box(Modifier.weight(1f)) { CenterState { CenterText(txt(R.string.hh_menu_empty), quiet = true) } }
            } else {
                // The scroll belongs to the category: a new menu in the same category keeps it.
                key(open?.id) { ProductGrid(entries, order.draft, actions.onProduct, Modifier.weight(1f)) }
            }
        }
    }
}

@Composable
private fun StaleMenu(loadedAt: Long) {
    if (loadedAt == 0L) return
    Text(
        txt(R.string.hh_menu_refresh_failed, clockOf(Instant.ofEpochMilli(loadedAt))),
        modifier = Modifier.padding(horizontal = 16.dp, vertical = 6.dp),
        style = PiliTheme.typography.body.copy(fontSize = 14.sp),
        color = PiliTheme.colors.accentWarning,
    )
}

@Composable
private fun MenuError(
    text: String,
    onRetry: () -> Unit,
    modifier: Modifier,
) {
    Box(modifier) {
        CenterState {
            CenterText(text)
            SideButton(txt(R.string.hh_retry), onRetry, Modifier.fillMaxWidth())
        }
    }
}

@Composable
private fun GreyMenu(modifier: Modifier) {
    Row(modifier.testTag("menu_loading")) {
        Box(Modifier.width(RailWidth).fillMaxHeight().background(PiliTheme.colors.bgSecondary))
        Column(Modifier.weight(1f).padding(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            repeat(GREY_ROWS) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    repeat(2) { Skeleton(ProductHeight, Modifier.weight(1f)) }
                }
            }
        }
    }
}

private val RailWidth = 96.dp

@Composable
private fun CategoryRail(
    categories: List<MenuCategory>,
    open: Long?,
    onCategory: (Long) -> Unit,
) {
    val colors = PiliTheme.colors
    Row(Modifier.width(RailWidth).fillMaxHeight().background(colors.bgSecondary)) {
        LazyColumn(Modifier.weight(1f).testTag("categories")) {
            items(categories, key = { it.id }) { category -> CategoryItem(category, category.id == open) { onCategory(category.id) } }
        }
        Box(Modifier.width(1.dp).fillMaxHeight().background(colors.border))
    }
}

@Composable
private fun CategoryItem(
    category: MenuCategory,
    chosen: Boolean,
    onClick: () -> Unit,
) {
    val colors = PiliTheme.colors
    val type = PiliTheme.typography
    Column(
        Modifier
            .fillMaxWidth()
            .height(56.dp)
            .background(if (chosen) colors.selectedBg else colors.bgSecondary)
            .clickable(role = Role.Tab, onClick = onClick)
            .semantics { selected = chosen }
            .testTag("category_${category.id}"),
    ) {
        Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.width(StripeWidth).fillMaxHeight().background(stripeColor(category)))
            Text(
                category.names.shown(),
                modifier = Modifier.padding(start = 7.dp, end = 4.dp),
                style = type.body.copy(fontSize = 15.sp, lineHeight = 18.sp, fontWeight = type.weightBold),
                color = if (chosen) colors.selectedFg else colors.textPrimary,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Hairline()
    }
}

@Composable
private fun MenuFooter(
    order: TableState,
    actions: MenuActions,
) {
    val hasDraft = order.draftCount > 0
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        PiliButton(
            onClick = actions.onOrder,
            modifier = (if (hasDraft) Modifier.width(124.dp) else Modifier.weight(1f)).height(MainButtonHeight).testTag("order"),
            variant = PiliButtonVariant.Secondary,
        ) {
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                ButtonText(txt(R.string.hh_menu_order), 16.sp)
                order.draft?.let { draft ->
                    val total = if (hasDraft) draft.estimateCents else order.view?.order?.totalCents
                    if (total != null) {
                        Text(
                            formatEuro(total),
                            style = PiliTheme.typography.figure.copy(fontSize = 14.sp, lineHeight = 18.sp),
                            color = PiliTheme.colors.textSecondary,
                            maxLines = 1,
                        )
                    }
                }
            }
        }
        if (hasDraft) {
            val review = txt(R.string.hh_menu_review, order.draftCount.toString())
            MainButton(review, actions.onOrder, Modifier.weight(1f).testTag("review"))
        }
    }
}

/** True while the draft can be changed. */
internal fun TableState.isEditable(): Boolean = draft?.state == DraftState.EDITING
