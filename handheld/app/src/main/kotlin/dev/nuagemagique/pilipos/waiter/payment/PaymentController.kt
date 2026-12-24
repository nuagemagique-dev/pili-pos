package dev.nuagemagique.pilipos.waiter.payment

import dev.nuagemagique.pilipos.waiter.core.AppLaunch
import dev.nuagemagique.pilipos.waiter.core.ErrorView
import dev.nuagemagique.pilipos.waiter.core.HandheldClientInterface
import dev.nuagemagique.pilipos.waiter.core.PaymentStep
import dev.nuagemagique.pilipos.waiter.core.PaymentView
import dev.nuagemagique.pilipos.waiter.core.Provider
import dev.nuagemagique.pilipos.waiter.data.Answer
import dev.nuagemagique.pilipos.waiter.data.AppStore
import dev.nuagemagique.pilipos.waiter.data.PlanStore
import dev.nuagemagique.pilipos.waiter.data.errorOrNull
import dev.nuagemagique.pilipos.waiter.data.valueOrNull
import dev.nuagemagique.pilipos.waiter.di.ApplicationScope
import dev.nuagemagique.pilipos.waiter.i18n.Codes
import dev.nuagemagique.pilipos.waiter.i18n.errorOf
import dev.nuagemagique.pilipos.waiter.i18n.with
import dev.nuagemagique.pilipos.waiter.nav.Navigator
import dev.nuagemagique.pilipos.waiter.nav.Place
import dev.nuagemagique.pilipos.waiter.printer.TicketDesk
import dev.nuagemagique.pilipos.waiter.ui.feedback.Feedback
import dev.nuagemagique.pilipos.waiter.ui.format.clockNow
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import timber.log.Timber
import javax.inject.Inject
import javax.inject.Singleton

/** After this the waiter may go on serving while a result is still on its way (UX section 8). */
private const val LEAVE_AFTER_MS = 10_000L

/**
 * The card payment, from Encaisser to the ticket.
 *
 * The core decides and writes down every step before it happens; this class only shows the step it is given, opens
 * what [HandheldClientInterface.paymentLaunch] or `paymentRecover` returns, once, and hands the answer back. It lives
 * with the process, so a rotation or a new activity changes nothing; after the end of the process the core knows
 * what was launched and [begin] goes on from there.
 */
@Singleton
@Suppress("TooManyFunctions", "LongParameterList")
class PaymentController
    @Inject
    constructor(
        private val store: AppStore,
        private val plan: PlanStore,
        private val apps: PaymentApps,
        private val tickets: TicketDesk,
        private val navigator: Navigator,
        private val feedback: Feedback,
        private val launcher: PaymentLauncher,
        @param:ApplicationScope private val scope: CoroutineScope,
    ) {
        private val state = MutableStateFlow<PaymentState?>(null)
        private val open = MutableStateFlow<List<PaymentView>>(emptyList())

        /** True from an accepted tap until its work has ended: the second tap of a double tap does nothing. */
        private var busy = false

        /** The last payment that went to the ticket screen: it goes there once. */
        private var paid: String? = null

        /** The payment screen, null when there is none. */
        val payment: StateFlow<PaymentState?> = state.asStateFlow()

        /** The payments of this device that are not finished. */
        val unfinished: StateFlow<List<PaymentView>> = open.asStateFlow()

        init {
            launcher.onAnswer = ::answered
            scope.launch { store.paymentChanges.collect(::changed) }
        }

        /** At the start, before any login: payments that were not finished are shown one after the other. */
        suspend fun begin() {
            refreshOpen()
            showNextUnfinished(open.value)
        }

        /** The Payer button: nothing is asked yet. */
        fun confirm(request: ChargeRequest) {
            if (state.value == null) state.value = PaymentState(request)
        }

        /** The Encaisser button, also for the rest of a bill and to try again. */
        fun charge() {
            val now = state.value ?: return
            if (busy || now.frame !in Chargeable) return
            once {
                val rest = (now.view?.step as? PaymentStep.Remaining)?.dueCents
                val request = if (rest == null) now.request else now.request.copy(amountCents = rest, articles = null)
                state.value = PaymentState(request, view = now.view.takeIf { rest == null }, checking = true)
                val refusal = whyNot()
                if (refusal != null) {
                    state.update { it?.copy(checking = false, error = refusal) }
                } else {
                    start(request)
                }
            }
        }

        /** The Réessayer button after a refusal: back to the confirmation, a new tap charges. */
        fun retry() {
            val now = state.value ?: return
            if (now.frame == PaymentFrame.REFUSED) state.value = PaymentState(now.request)
        }

        /** The Vérifier button: asks the payment app, never charges. */
        fun check() {
            val reference =
                state.value
                    ?.takeIf { it.frame == PaymentFrame.UNKNOWN }
                    ?.view
                    ?.reference ?: return
            once { recover(reference) }
        }

        /** Shows an unfinished payment again. */
        fun show(reference: String) {
            val view = open.value.firstOrNull { it.reference == reference } ?: return
            if (state.value == null) scope.launch { shown(view) }
        }

        /** Fermer, and back where the frame allows it. A payment the till never confirmed is given up. */
        fun close() {
            val now = state.value ?: return
            val view = now.view
            if (busy || !now.closable()) return
            state.value = null
            scope.launch {
                if (view?.step == PaymentStep.Requested) store.ask { it.paymentGiveUp(view.reference) }
                val rest = open.value.filterNot { it.reference == view?.reference }
                refreshOpen()
                if (store.app.value.user == null) showNextUnfinished(rest)
            }
        }

        private fun once(work: suspend () -> Unit) {
            if (busy) return
            busy = true
            scope.launch {
                try {
                    work()
                } finally {
                    busy = false
                }
            }
        }

        /** What stops a charge before anything is written down, or null. */
        private suspend fun whyNot(): ErrorView? {
            val status = store.refreshStatus()
            val provider = status.valueOrNull()?.provider ?: return status.errorOrNull()
            return when {
                provider == Provider.NONE -> errorOf(Codes.PAYMENT_DISABLED)
                !apps.isInstalled(provider) -> errorOf(Codes.PAYMENT_APP_MISSING)
                else -> null
            }
        }

        private suspend fun start(request: ChargeRequest) {
            when (val answer = store.ask { it.paymentStart(request.orderId, request.amountCents) }) {
                is Answer.Ok -> shown(answer.value)
                is Answer.Failed -> {
                    val amount =
                        answer.error
                            .takeIf { it.code == Codes.AMOUNT_CHANGED }
                            ?.params
                            ?.get("amount")
                            ?.toLongOrNull()
                    val next = if (amount == null) request else request.copy(amountCents = amount, articles = null)
                    state.value = PaymentState(next, error = answer.error.with("table", request.label))
                }
            }
        }

        /** Shows [view] and does what its step asks for by itself. */
        private suspend fun shown(view: PaymentView) {
            if (view.reference == paid) return
            val before = state.value
            val request = before?.request ?: view.request()
            state.value =
                PaymentState(
                    request,
                    view = view,
                    checking = view.step == PaymentStep.ReadyToLaunch,
                    error = view.message.takeIf { view.step == PaymentStep.Requested },
                    canLeave = before?.canLeave == true,
                    checkedAt = if (before?.recovering == true && view.step == PaymentStep.Unknown) clockNow() else null,
                )
            when (view.step) {
                PaymentStep.ReadyToLaunch -> launch(view.reference) { it.paymentLaunch(view.reference) }
                PaymentStep.NeedsRecovery -> if (!launcher.isAwaiting(view.reference)) recover(view.reference)
                is PaymentStep.Reporting -> reporting(view)
                PaymentStep.Signed -> paid(view, request)
                PaymentStep.Unknown, PaymentStep.Declined, PaymentStep.FinishAtTill, PaymentStep.WaitingForSale -> feedback.result()
                else -> Unit
            }
            refreshOpen()
        }

        private suspend fun recover(reference: String) {
            state.update { it?.copy(recovering = true, error = null) }
            launch(reference) { it.paymentRecover(reference) }
        }

        /** Opens the payment app with what [intent] returns; a refusal of the core shows the payment as it is. */
        private suspend fun launch(
            reference: String,
            intent: (HandheldClientInterface) -> AppLaunch,
        ) {
            launcher.awaitHost()
            when (val launch = store.ask { intent(it) }) {
                is Answer.Ok -> {
                    if (state.value?.recovering != true) reread(reference)
                    launcher.open(reference, launch.value)
                }
                is Answer.Failed -> {
                    Timber.w("payment app not opened: %s", launch.error.code)
                    reread(reference, launch.error)
                }
            }
        }

        /** The frame of the payment as the core has it, without acting on it. */
        private suspend fun reread(
            reference: String,
            error: ErrorView? = null,
        ) {
            val view = store.ask { it.payment(reference) }.valueOrNull() ?: return
            state.update { it?.copy(view = view, checking = false, recovering = false, error = error) }
        }

        /** What the payment app returned for [reference], null when nothing came back. */
        private fun answered(
            reference: String,
            extras: Map<String, String>?,
        ) {
            scope.launch {
                var answer = store.ask { it.paymentAnswer(reference, extras) }
                // The answer exists only here: a disk that fails once must not lose it.
                repeat(ANSWER_TRIES) {
                    if (answer is Answer.Failed) {
                        delay(ANSWER_RETRY_MS)
                        answer = store.ask { it.paymentAnswer(reference, extras) }
                    }
                }
                when (val last = answer) {
                    is Answer.Ok -> shown(last.value)
                    is Answer.Failed -> reread(reference, last.error)
                }
            }
        }

        /** The till has something new about a payment, on the screen or not. */
        private suspend fun changed(reference: String) {
            val view = store.ask { it.payment(reference) }.valueOrNull() ?: return
            if (state.value?.view?.reference == reference) {
                if (state.value?.recovering != true && !launcher.isAwaiting(reference)) shown(view)
                return
            }
            view.ticketJob?.takeIf { view.step == PaymentStep.Signed }?.let { tickets.printQuietly(it) }
            refreshOpen()
        }

        private suspend fun paid(
            view: PaymentView,
            request: ChargeRequest,
        ) {
            paid = view.reference
            feedback.result()
            navigator.leave(Place.Order(view.table))
            tickets.showTicket(view.ticketJob, request.label, view.amountCents)
            state.value = null
        }

        private suspend fun reporting(view: PaymentView) {
            scope.launch {
                delay(LEAVE_AFTER_MS)
                state.update { if (it?.view?.reference == view.reference) it.copy(canLeave = true) else it }
            }
            // The till may have answered before this screen was up: its event is gone then.
            val now = store.ask { it.payment(view.reference) }.valueOrNull() ?: return
            if (now.step != view.step) shown(now)
        }

        private suspend fun refreshOpen() {
            store.ask { it.openPayments() }.valueOrNull()?.let { open.value = it }
        }

        private suspend fun showNextUnfinished(among: List<PaymentView>) {
            val next = among.firstOrNull() ?: return
            if (state.value == null) shown(next)
        }

        private fun PaymentState.closable() = frame !in NoWayOut && (frame != PaymentFrame.REPORTING || canLeave)

        private fun PaymentView.request() = ChargeRequest(table, plan.labelOf(table), orderId, amountCents, articles = null)

        private companion object {
            /** Where the button of the frame charges. */
            val Chargeable = setOf(PaymentFrame.CONFIRM, PaymentFrame.REMAINING)

            val NoWayOut =
                setOf(PaymentFrame.CHECKING, PaymentFrame.IN_APP, PaymentFrame.RECOVERING, PaymentFrame.DONE)
            const val ANSWER_TRIES = 3
            const val ANSWER_RETRY_MS = 500L
        }
    }
