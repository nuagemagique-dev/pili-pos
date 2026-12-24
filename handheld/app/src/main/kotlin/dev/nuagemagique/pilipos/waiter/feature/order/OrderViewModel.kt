package dev.nuagemagique.pilipos.waiter.feature.order

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dagger.hilt.android.lifecycle.HiltViewModel
import dev.nuagemagique.pilipos.waiter.core.DraftView
import dev.nuagemagique.pilipos.waiter.core.HandheldClientInterface
import dev.nuagemagique.pilipos.waiter.data.Answer
import dev.nuagemagique.pilipos.waiter.data.AppStore
import dev.nuagemagique.pilipos.waiter.data.MenuStore
import dev.nuagemagique.pilipos.waiter.data.TableSession
import dev.nuagemagique.pilipos.waiter.payment.ChargeRequest
import dev.nuagemagique.pilipos.waiter.payment.PaymentController
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch
import javax.inject.Inject

/** The sheet over the order. */
sealed interface OrderSheet {
    data class Note(
        val key: String,
    ) : OrderSheet

    data object Clear : OrderSheet

    data object BillAgain : OrderSheet
}

/** The order of the open table. */
@HiltViewModel
@Suppress("TooManyFunctions")
class OrderViewModel
    @Inject
    constructor(
        store: AppStore,
        menu: MenuStore,
        private val session: TableSession,
        private val desk: OrderDesk,
        private val payments: PaymentController,
    ) : ViewModel() {
        private val open = MutableStateFlow<OrderSheet?>(null)

        val sheet: StateFlow<OrderSheet?> = open.asStateFlow()

        val ui: StateFlow<OrderUi> =
            combine(session.table, menu.menu, desk.desks, store.app) { table, dishes, desks, app ->
                OrderUi(
                    table = table,
                    menu = dishes,
                    desk = desks[table.number] ?: DeskState(),
                    canCharge = app.user?.canCharge == true,
                    training = app.training,
                    provider = app.status?.provider,
                )
            }.stateIn(viewModelScope, SharingStarted.Eagerly, OrderUi(session.table.value))

        fun open(number: Int) {
            open.value = null
            session.open(number)
        }

        fun show(sheet: OrderSheet?) {
            open.value = sheet
        }

        fun retry() = session.open(session.table.value.number)

        fun send() = desk.send(session.table.value.number)

        fun unlock() = desk.unlock(session.table.value.number)

        fun understood() = desk.understood(session.table.value.number)

        /** The Addition button: a second bill of the same order is asked first, as each one signs an event. */
        fun bill(again: Boolean = false) {
            val view = session.table.value.view ?: return
            val order = view.order ?: return
            open.value = OrderSheet.BillAgain.takeIf { view.card.preBillPrinted && !again }
            if (open.value == null) desk.bill(view.card.number, order.orderId)
        }

        /** The Payer button. */
        fun pay() {
            val view = session.table.value.view ?: return
            val order = view.order ?: return
            val articles = order.lines.sumOf { it.quantity }.takeIf { order.paidCents == 0L }
            payments.confirm(ChargeRequest(view.card.number, view.card.label, order.orderId, order.dueCents, articles))
        }

        fun clear() {
            open.value = null
            viewModelScope.launch { told(session.clear()) }
        }

        fun edit(change: (HandheldClientInterface, Int) -> DraftView) {
            open.value = null
            viewModelScope.launch { told(session.edit(change)) }
        }

        private fun told(answer: Answer<DraftView>) = desk.tell(session.table.value.number, (answer as? Answer.Failed)?.error)
    }
