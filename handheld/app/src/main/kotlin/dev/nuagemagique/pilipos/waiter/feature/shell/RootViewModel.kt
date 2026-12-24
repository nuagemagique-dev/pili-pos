package dev.nuagemagique.pilipos.waiter.feature.shell

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dagger.hilt.android.lifecycle.HiltViewModel
import dev.nuagemagique.pilipos.waiter.core.PaymentStep
import dev.nuagemagique.pilipos.waiter.core.PaymentView
import dev.nuagemagique.pilipos.waiter.core.PrintJob
import dev.nuagemagique.pilipos.waiter.core.TableCard
import dev.nuagemagique.pilipos.waiter.data.AppState
import dev.nuagemagique.pilipos.waiter.data.AppStore
import dev.nuagemagique.pilipos.waiter.data.DevicePreferences
import dev.nuagemagique.pilipos.waiter.data.PlanState
import dev.nuagemagique.pilipos.waiter.data.PlanStore
import dev.nuagemagique.pilipos.waiter.nav.IdleLock
import dev.nuagemagique.pilipos.waiter.nav.Navigator
import dev.nuagemagique.pilipos.waiter.nav.Place
import dev.nuagemagique.pilipos.waiter.payment.PaymentController
import dev.nuagemagique.pilipos.waiter.payment.PaymentState
import dev.nuagemagique.pilipos.waiter.printer.TicketDesk
import dev.nuagemagique.pilipos.waiter.printer.TicketState
import dev.nuagemagique.pilipos.waiter.ui.components.BannerAction
import dev.nuagemagique.pilipos.waiter.ui.feedback.ToastStore
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.stateIn
import javax.inject.Inject

/** What decides which screen is shown. */
data class RootState(
    val app: AppState = AppState(),
    val place: Place = Place.Tables,
    val payment: PaymentState? = null,
    val ticket: TicketState? = null,
    val unsure: PrintJob? = null,
)

/** What the shell shows around the screens. */
data class Around(
    val unfinished: List<PaymentView> = emptyList(),
    val ticketWaiting: Boolean = false,
    val idleSeconds: Int? = null,
)

/** The state of the whole app, from the stores that live with the process. */
@HiltViewModel
@Suppress("LongParameterList")
class RootViewModel
    @Inject
    constructor(
        store: AppStore,
        private val navigator: Navigator,
        private val payments: PaymentController,
        private val tickets: TicketDesk,
        private val plan: PlanStore,
        idle: IdleLock,
        val toasts: ToastStore,
        val preferences: DevicePreferences,
    ) : ViewModel() {
        val root: StateFlow<RootState> =
            combine(store.app, navigator.place, payments.payment, tickets.ticket, tickets.unsure, ::RootState)
                .stateIn(viewModelScope, SharingStarted.Eagerly, RootState())

        val around: StateFlow<Around> =
            combine(payments.unfinished, tickets.toPrint, idle.warning) { open, jobs, seconds -> Around(open, jobs.isNotEmpty(), seconds) }
                .stateIn(viewModelScope, SharingStarted.Eagerly, Around())

        val tables: StateFlow<PlanState> = plan.plan

        init {
            // From the charge until the ticket is done the lock stands still (UX section 3).
            idle.paused = { payments.payment.value != null || tickets.ticket.value != null || tickets.unsure.value != null }
        }

        fun go(place: Place) = navigator.go(place)

        fun reloadTables() = plan.retry()

        fun labelOf(table: Int): String = plan.labelOf(table)

        fun tablesWithDraft(): List<String> = plan.tablesWithDraft()

        /** A tap on a table: its payment when that is unknown, its order, or the menu when it is free. */
        fun openTable(card: TableCard) {
            val unknown = payments.unfinished.value.firstOrNull { it.table == card.number && it.step == PaymentStep.Unknown }
            when {
                unknown != null -> payments.show(unknown.reference)
                card.orderId != null || card.draftCount > 0u -> navigator.go(Place.Order(card.number))
                else -> navigator.go(Place.Menu(card.number))
            }
        }

        fun onBanner(action: BannerAction) {
            when (action) {
                BannerAction.VIEW_PAYMENT -> showUnfinished()
                BannerAction.PRINT_TICKET -> tickets.showWaiting()
            }
        }

        /** The unfinished payment of the open table, else the oldest one. */
        fun showUnfinished() {
            val table = (navigator.place.value as? Place.Order)?.table
            val open = payments.unfinished.value
            (open.firstOrNull { it.table == table } ?: open.firstOrNull())?.let { payments.show(it.reference) }
        }

        val paymentActions = payments
        val ticketActions = tickets
    }
