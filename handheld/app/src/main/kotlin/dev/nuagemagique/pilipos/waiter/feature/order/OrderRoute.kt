package dev.nuagemagique.pilipos.waiter.feature.order

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.hilt.navigation.compose.hiltViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.feature.menu.NoteSheet
import dev.nuagemagique.pilipos.waiter.i18n.txt
import dev.nuagemagique.pilipos.waiter.nav.Place
import dev.nuagemagique.pilipos.waiter.ui.components.ConfirmSheet
import dev.nuagemagique.pilipos.waiter.ui.components.Shell

/** The order of table [table] with its questions. */
@Composable
fun OrderRoute(
    shell: Shell,
    table: Int,
    onGo: (Place) -> Unit,
) {
    val vm: OrderViewModel = hiltViewModel()
    val ui by vm.ui.collectAsStateWithLifecycle()
    val sheet by vm.sheet.collectAsStateWithLifecycle()
    LaunchedEffect(table) { vm.open(table) }
    val actions =
        remember(vm, table) {
            OrderActions(
                onBack = { onGo(Place.Tables) },
                onAdd = { onGo(Place.Menu(table)) },
                onSend = vm::send,
                onUnlock = vm::unlock,
                onBill = { vm.bill() },
                onPay = vm::pay,
                onClear = { vm.show(OrderSheet.Clear) },
                onUnderstood = vm::understood,
                onRetry = vm::retry,
                onQuantity = { key, quantity -> vm.edit { client, number -> client.draftSetQuantity(number, key, quantity) } },
                onNote = { vm.show(OrderSheet.Note(it)) },
            )
        }
    // The first frame after a change of table still has the other one.
    if (ui.table.number != table) return
    OrderScreen(shell, ui, actions)
    OrderSheets(vm, ui, sheet)
}

@Composable
private fun OrderSheets(
    vm: OrderViewModel,
    ui: OrderUi,
    sheet: OrderSheet?,
) {
    val close = { vm.show(null) }
    when (sheet) {
        null -> Unit
        OrderSheet.Clear ->
            ConfirmSheet(
                title = txt(R.string.hh_order_clear_title, ui.table.draftCount.toString()),
                text = txt(R.string.hh_order_clear_text),
                confirm = txt(R.string.hh_order_clear),
                onConfirm = vm::clear,
                onCancel = close,
                destructive = true,
            )
        OrderSheet.BillAgain ->
            ConfirmSheet(
                title = txt(R.string.hh_bill_again_title),
                text = txt(R.string.hh_bill_again_text, ui.table.label),
                confirm = txt(R.string.hh_bill_again),
                onConfirm = { vm.bill(again = true) },
                onCancel = close,
            )
        is OrderSheet.Note ->
            ui.table.draft
                ?.lines
                ?.firstOrNull { it.key == sheet.key }
                ?.let { line ->
                    NoteSheet(
                        line = line,
                        quickNotes =
                            ui.menu.menu
                                ?.quickNotes
                                .orEmpty(),
                        onSave = { note -> vm.edit { client, number -> client.draftSetNote(number, line.key, note) } },
                        onDismiss = close,
                    )
                }
    }
}
