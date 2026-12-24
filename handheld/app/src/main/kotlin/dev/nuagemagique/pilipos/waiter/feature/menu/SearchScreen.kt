package dev.nuagemagique.pilipos.waiter.feature.menu

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.core.DraftView
import dev.nuagemagique.pilipos.waiter.data.MenuEntry
import dev.nuagemagique.pilipos.waiter.data.MenuState
import dev.nuagemagique.pilipos.waiter.i18n.txt
import dev.nuagemagique.pilipos.waiter.ui.components.CenterState
import dev.nuagemagique.pilipos.waiter.ui.components.CenterText
import dev.nuagemagique.pilipos.waiter.ui.components.IconSquare
import dev.nuagemagique.pilipos.waiter.ui.components.Screen
import dev.nuagemagique.pilipos.waiter.ui.components.Shell
import dev.nuagemagique.pilipos.waiter.ui.components.TextEntry
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme

/** The search of the menu (M2): on this device, also without the till. A tap adds and keeps the list. */
@Composable
fun SearchScreen(
    shell: Shell,
    menu: MenuState,
    draft: DraftView?,
    query: String,
    onQuery: (String) -> Unit,
    onProduct: (MenuEntry) -> Unit,
    onClose: () -> Unit,
) {
    val found = remember(menu, query) { searchMenu(menu.entries.values, query) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(focus) { focus.requestFocus() }
    Screen(
        shell = shell,
        header = {
            Row(
                Modifier
                    .fillMaxWidth()
                    .background(PiliTheme.colors.bgSecondary)
                    .height(PiliTheme.dimens.headerHeight)
                    .padding(start = 4.dp, end = 16.dp),
                horizontalArrangement = Arrangement.spacedBy(4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconSquare(Icons.AutoMirrored.Outlined.ArrowBack, txt(R.string.hh_back), onClose, Modifier.testTag("back"))
                TextEntry(
                    value = query,
                    onValue = onQuery,
                    hint = txt(R.string.hh_menu_search),
                    modifier = Modifier.weight(1f).focusRequester(focus).testTag("query"),
                    height = 48.dp,
                    outline = 1.dp,
                    keyboard = KeyboardOptions(imeAction = ImeAction.Search),
                )
            }
        },
    ) {
        if (found.isEmpty() && query.isNotBlank()) {
            CenterState { CenterText(txt(R.string.hh_menu_search_none, query), quiet = true) }
        } else {
            ProductGrid(found, draft, onProduct, Modifier.weight(1f))
        }
    }
}
