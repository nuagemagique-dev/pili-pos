package dev.nuagemagique.pilipos.waiter.feature.menu

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.hilt.navigation.compose.hiltViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.nuagemagique.pilipos.waiter.nav.Place
import dev.nuagemagique.pilipos.waiter.ui.components.BackPress
import dev.nuagemagique.pilipos.waiter.ui.components.Shell

/** The menu of table [table] with its search and its sheets. */
@Composable
fun MenuRoute(
    shell: Shell,
    table: Int,
    onGo: (Place) -> Unit,
) {
    val vm: MenuViewModel = hiltViewModel()
    val ui by vm.ui.collectAsStateWithLifecycle()
    val menu by vm.menu.collectAsStateWithLifecycle()
    val order by vm.order.collectAsStateWithLifecycle()
    LaunchedEffect(table) { vm.open(table) }
    val leave = {
        val hasOrder = order.draftCount > 0 || order.view?.order != null
        onGo(if (hasOrder) Place.Order(table) else Place.Tables)
    }
    BackPress { if (ui.query != null) vm.change { it.copy(query = null) } else leave() }
    val query = ui.query
    if (query == null) {
        val actions =
            remember(vm, table, leave) {
                MenuActions(
                    onBack = leave,
                    onOrder = { onGo(Place.Order(table)) },
                    onSearch = { vm.change { it.copy(query = "") } },
                    onCategory = { id -> vm.change { it.copy(category = id) } },
                    onProduct = vm::tap,
                    onQuantity = vm::setQuantity,
                    onNote = { key -> vm.change { it.copy(noteKey = key) } },
                    onRetry = vm::retry,
                )
            }
        MenuScreen(shell, menu, order, ui.category, actions)
    } else {
        SearchScreen(
            shell = shell,
            menu = menu,
            draft = order.draft,
            query = query,
            onQuery = { typed -> vm.change { it.copy(query = typed) } },
            onProduct = vm::tap,
            onClose = { vm.change { it.copy(query = null) } },
        )
    }
    ui.picks?.let { picks ->
        OptionsSheet(
            picks = picks,
            onPicks = { next -> vm.change { it.copy(picks = next) } },
            onAdd = vm::addPicks,
            onDismiss = { vm.change { it.copy(picks = null) } },
        )
    }
    order.draft?.lines?.firstOrNull { it.key == ui.noteKey }?.let { line ->
        NoteSheet(
            line = line,
            quickNotes = menu.menu?.quickNotes.orEmpty(),
            onSave = { vm.setNote(line.key, it) },
            onDismiss = { vm.change { it.copy(noteKey = null) } },
        )
    }
}
