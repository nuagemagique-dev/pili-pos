package dev.nuagemagique.pilipos.waiter.feature.order

import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.core.ErrorView
import dev.nuagemagique.pilipos.waiter.core.SendView
import dev.nuagemagique.pilipos.waiter.core.SlipState
import dev.nuagemagique.pilipos.waiter.data.Answer
import dev.nuagemagique.pilipos.waiter.data.AppStore
import dev.nuagemagique.pilipos.waiter.data.MenuStore
import dev.nuagemagique.pilipos.waiter.data.PlanStore
import dev.nuagemagique.pilipos.waiter.data.TableSession
import dev.nuagemagique.pilipos.waiter.di.ApplicationScope
import dev.nuagemagique.pilipos.waiter.i18n.Codes
import dev.nuagemagique.pilipos.waiter.i18n.UiText
import dev.nuagemagique.pilipos.waiter.i18n.errorText
import dev.nuagemagique.pilipos.waiter.i18n.with
import dev.nuagemagique.pilipos.waiter.nav.Navigator
import dev.nuagemagique.pilipos.waiter.nav.Place
import dev.nuagemagique.pilipos.waiter.printer.TicketDesk
import dev.nuagemagique.pilipos.waiter.ui.feedback.ToastStore
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import javax.inject.Inject
import javax.inject.Singleton

/** What runs for a table, and how the last try ended. */
data class DeskState(
    val sending: Boolean = false,
    val billing: Boolean = false,
    val error: ErrorView? = null,
    /** Sent, but no slip in the kitchen: stays until it is read. */
    val slip: SlipState? = null,
)

/**
 * Sends drafts and asks for bills. In the scope of the app: going back to the tables does not stop a send, and its
 * result is told wherever the waiter is by then.
 */
@Singleton
@Suppress("LongParameterList")
class OrderDesk
    @Inject
    constructor(
        private val store: AppStore,
        private val session: TableSession,
        private val plan: PlanStore,
        private val menu: MenuStore,
        private val navigator: Navigator,
        private val tickets: TicketDesk,
        private val toasts: ToastStore,
        @param:ApplicationScope private val scope: CoroutineScope,
    ) {
        private val state = MutableStateFlow<Map<Int, DeskState>>(emptyMap())
        val desks: StateFlow<Map<Int, DeskState>> = state.asStateFlow()

        /** Sends the draft of [table], or the same send again. */
        fun send(table: Int) {
            if (state.value[table]?.sending == true) return
            val articles = session.table.value.draftCount
            set(table) { DeskState(sending = true) }
            scope.launch {
                val answer = store.ask { it.draftSend(table) }
                set(table) { it.copy(sending = false) }
                when (answer) {
                    is Answer.Ok -> sent(table, articles, answer.value)
                    is Answer.Failed -> refused(table, answer.error)
                }
                session.reload()
                plan.reload()
            }
        }

        /** Unlocks an unconfirmed draft, only when the till never got it. */
        fun unlock(table: Int) {
            if (state.value[table]?.sending == true) return
            set(table) { DeskState(sending = true) }
            scope.launch {
                val error = (store.ask { it.draftUnlock(table) } as? Answer.Failed)?.error
                set(table) { DeskState() }
                if (error?.code == Codes.DRAFT_LOCKED) {
                    toasts.error(UiText(R.string.hh_send_unlock_refused))
                } else if (error != null) {
                    set(table) { DeskState(error = error) }
                }
                session.reload()
            }
        }

        /** Asks for the bill of [orderId] and prints it. */
        fun bill(
            table: Int,
            orderId: Long,
        ) {
            if (state.value[table]?.billing == true) return
            set(table) { DeskState(billing = true) }
            scope.launch {
                when (val answer = store.ask { it.preBill(orderId) }) {
                    is Answer.Ok -> {
                        set(table) { DeskState() }
                        tickets.showBill(answer.value)
                        navigator.leave(Place.Order(table))
                    }
                    is Answer.Failed -> set(table) { DeskState(error = named(table, answer.error)) }
                }
                session.reload()
            }
        }

        /** Shows [error] of an edit of [table] over its buttons; null takes the last one away. */
        fun tell(
            table: Int,
            error: ErrorView?,
        ) = set(table) { it.copy(error = error?.let { named(table, it) }) }

        /** The Compris button. */
        fun understood(table: Int) = set(table) { it.copy(slip = null) }

        private fun sent(
            table: Int,
            articles: Int,
            result: SendView,
        ) {
            val label = result.order.label
            val here = navigator.place.value == Place.Order(table)
            val failed = result.kitchenSlip == SlipState.NO_PRINTER || result.kitchenSlip == SlipState.FAILED
            when {
                // The order screen says so (E4).
                !result.registered -> if (!here) toasts.error(UiText(R.string.hh_send_pending_text))
                failed && here -> set(table) { it.copy(slip = result.kitchenSlip) }
                failed -> toasts.error(slipText(result.kitchenSlip))
                else -> {
                    navigator.leave(Place.Order(table))
                    toasts.success(doneText(label, articles, result.kitchenSlip))
                }
            }
        }

        private fun refused(
            table: Int,
            error: ErrorView,
        ) {
            if (error.code == Codes.PRODUCT_SOLD_OUT) menu.retry()
            // Without an answer the draft itself says "not confirmed" (E3).
            if (error.code == Codes.OFFLINE) return
            val shown = named(table, error)
            set(table) { it.copy(error = shown) }
            if (navigator.place.value != Place.Order(table)) toasts.error(errorText(shown))
        }

        /** The label of the table and the name of the product in place of their numbers. */
        private fun named(
            table: Int,
            error: ErrorView,
        ): ErrorView {
            val product =
                error.params["product"]
                    ?.toLongOrNull()
                    ?.let { menu.menu.value.entries[it] }
                    ?.product
                    ?.names
                    ?.name
            val labelled = error.with("table", plan.labelOf(table))
            return if (product == null) labelled else labelled.with("product", product)
        }

        private fun set(
            table: Int,
            change: (DeskState) -> DeskState,
        ) = state.update { it + (table to change(it[table] ?: DeskState())) }
    }

/** What to do when the kitchen has no slip. */
internal fun slipText(slip: SlipState): UiText =
    UiText(if (slip == SlipState.NO_PRINTER) R.string.hh_send_no_printer else R.string.hh_send_slip_failed)

private fun doneText(
    label: String,
    articles: Int,
    slip: SlipState,
): UiText =
    when {
        slip == SlipState.NOTHING_TO_PRINT -> UiText(R.string.hh_send_done_no_slip, label)
        articles == 1 -> UiText(R.string.hh_send_done_one, label)
        else -> UiText(R.string.hh_send_done_other, label, articles.toString())
    }
