package dev.nuagemagique.pilipos.waiter.printer

import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.core.ErrorView
import dev.nuagemagique.pilipos.waiter.core.PrintJob
import dev.nuagemagique.pilipos.waiter.core.PrintKind
import dev.nuagemagique.pilipos.waiter.core.PrintState
import dev.nuagemagique.pilipos.waiter.core.SlipState
import dev.nuagemagique.pilipos.waiter.data.Answer
import dev.nuagemagique.pilipos.waiter.data.AppStore
import dev.nuagemagique.pilipos.waiter.data.valueOrNull
import dev.nuagemagique.pilipos.waiter.di.ApplicationScope
import dev.nuagemagique.pilipos.waiter.i18n.Codes
import dev.nuagemagique.pilipos.waiter.i18n.UiText
import dev.nuagemagique.pilipos.waiter.i18n.errorOf
import dev.nuagemagique.pilipos.waiter.ui.feedback.ToastStore
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import javax.inject.Inject
import javax.inject.Singleton

/** How long the "printed" screen stays (UX section 8). */
private const val DONE_MS = 3000L

/** The screen of one document: K1 and K2 for the VAT ticket, A1 for the bill. */
data class TicketState(
    /** Null when the till has nothing for this device to print. */
    val jobId: String?,
    val kind: PrintKind,
    val label: String,
    val amountCents: Long,
    val printing: Boolean = false,
    val printed: Boolean = false,
    /** Why it was not printed: nothing came out, a new try is safe. */
    val problem: ErrorView? = null,
    /** The bill also sent lines, and their kitchen slip did not come out for this reason. */
    val unsent: SlipState? = null,
)

private sealed interface Printed {
    data object Yes : Printed

    data class No(
        val error: ErrorView,
    ) : Printed

    /** The original came out of the printer of the till meanwhile; the core dropped the job. */
    data object AtTill : Printed

    /** The question K3 is open for this job. */
    data object Unsure : Printed
}

private val AtTillText = UiText(R.string.hh_err_print_already_done)

private fun PrintJob.ticket() =
    TicketState(id, kind, tableLabel, amountCents, unsent = kitchenSlip?.takeIf { it == SlipState.NO_PRINTER || it == SlipState.FAILED })

/** Prints what the core keeps, each job once, and asks a person when nobody can know whether the paper came out. */
@Singleton
@Suppress("TooManyFunctions")
class TicketDesk
    @Inject
    constructor(
        private val store: AppStore,
        private val printer: ReceiptPrinter,
        private val toasts: ToastStore,
        @param:ApplicationScope private val scope: CoroutineScope,
    ) {
        private val state = MutableStateFlow<TicketState?>(null)
        private val question = MutableStateFlow<PrintJob?>(null)
        private val waiting = MutableStateFlow<List<PrintJob>>(emptyList())

        /** One document at a time, whoever asks. */
        private val paper = Mutex()

        /** The ticket screen, null when there is none. */
        val ticket: StateFlow<TicketState?> = state.asStateFlow()

        /** The job whose print was cut short: did the paper come out? */
        val unsure: StateFlow<PrintJob?> = question.asStateFlow()

        /** Jobs that wait for paper or a closed cover. */
        val toPrint: StateFlow<List<PrintJob>> = waiting.asStateFlow()

        /** At the start: what was being printed when the process ended is a question, the rest waits. */
        suspend fun begin() = paper.withLock { refresh() }

        /** The paid screen; it prints [jobId] by itself. */
        fun showTicket(
            jobId: String?,
            label: String,
            amountCents: Long,
        ) = show(TicketState(jobId, PrintKind.VAT_TICKET, label, amountCents))

        /** The screen of the bill; it prints [job] by itself. */
        fun showBill(job: PrintJob) = show(job.ticket())

        /** A ticket that waited, from its banner. */
        fun showWaiting() {
            val job = waiting.value.firstOrNull() ?: return
            if (state.value == null) show(job.ticket())
        }

        /** The Imprimer button after a problem. */
        fun printAgain() {
            val now = state.value?.takeIf { it.problem != null && !it.printing } ?: return
            show(now.copy(problem = null))
        }

        /** Terminer, or Plus tard: the job stays with the core when it was not printed. */
        fun leave() {
            if (state.value?.printing != true) state.value = null
        }

        /** A payment that was signed later prints without a screen; a problem shows in the banner. */
        fun printQuietly(jobId: String) {
            scope.launch {
                when (print(jobId)) {
                    Printed.Yes -> toasts.success(UiText(R.string.hh_ticket_done))
                    Printed.AtTill -> toasts.success(AtTillText)
                    else -> Unit
                }
            }
        }

        /** The answer to [unsure]. */
        fun answer(cameOut: Boolean) {
            val job = question.value ?: return
            question.value = null
            scope.launch {
                paper.withLock {
                    store.ask { if (cameOut) it.printDone(job.id) else it.printFailed(job.id, Codes.PRINT_UNAVAILABLE) }
                    refresh()
                }
                if (!cameOut && state.value == null) show(job.ticket())
            }
        }

        private fun show(ticket: TicketState) {
            val id = ticket.jobId
            state.value = ticket.copy(printing = id != null, printed = id == null)
            scope.launch {
                val result = if (id == null) Printed.Yes else print(id)
                when (result) {
                    Printed.Yes -> done(ticket)
                    is Printed.No -> state.update { it?.copy(printing = false, problem = result.error) }
                    Printed.Unsure -> state.value = null
                    Printed.AtTill -> {
                        state.value = null
                        toasts.success(AtTillText)
                    }
                }
            }
        }

        private suspend fun done(ticket: TicketState) {
            if (ticket.kind == PrintKind.PRE_BILL) {
                state.value = null
                when (ticket.unsent) {
                    SlipState.NO_PRINTER -> toasts.error(UiText(R.string.hh_bill_no_printer, ticket.label))
                    SlipState.FAILED -> toasts.error(UiText(R.string.hh_bill_slip_failed, ticket.label))
                    else -> toasts.success(UiText(R.string.hh_bill_done, ticket.label))
                }
                return
            }
            state.update { it?.copy(printing = false, printed = true) }
            delay(DONE_MS)
            state.update { now -> now?.takeUnless { it.jobId == ticket.jobId && it.printed } }
        }

        private suspend fun print(id: String): Printed =
            paper.withLock {
                val job =
                    when (val jobs = store.ask { it.printJobs() }) {
                        is Answer.Failed -> return@withLock Printed.No(jobs.error)
                        // Not there any more: it was printed, there is no second original.
                        is Answer.Ok -> jobs.value.firstOrNull { it.id == id } ?: return@withLock Printed.Yes
                    }
                val result = if (job.state == PrintState.UNSURE) Printed.Unsure else onPaper(job)
                refresh()
                result
            }

        @Suppress("ReturnCount") // One per refusal.
        private suspend fun onPaper(job: PrintJob): Printed {
            printer.state().code?.let { return Printed.No(errorOf(it)) }
            // Written down before the first byte: a stop from here on is a question, never a second ticket.
            val starting = store.ask { it.printStarting(job.id) }
            if (starting is Answer.Failed) {
                return if (starting.error.code == Codes.PRINT_ALREADY_DONE) Printed.AtTill else Printed.No(starting.error)
            }
            return when (printer.print(job.escpos)) {
                PrintOutcome.PRINTED -> {
                    store.ask { it.printDone(job.id) }
                    Printed.Yes
                }
                PrintOutcome.NOTHING_SENT -> {
                    store.ask { it.printFailed(job.id, Codes.PRINT_UNAVAILABLE) }
                    Printed.No(errorOf(Codes.PRINT_UNAVAILABLE))
                }
                PrintOutcome.UNKNOWN -> Printed.Unsure
            }
        }

        private suspend fun refresh() {
            val jobs = store.ask { it.printJobs() }.valueOrNull() ?: return
            waiting.value = jobs.filter { it.state == PrintState.WAITING }
            question.value = jobs.firstOrNull { it.state == PrintState.UNSURE }
        }
    }
