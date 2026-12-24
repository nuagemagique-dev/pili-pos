package dev.nuagemagique.pilipos.waiter

import dev.nuagemagique.pilipos.waiter.core.AppLaunch
import dev.nuagemagique.pilipos.waiter.core.ClientEvent
import dev.nuagemagique.pilipos.waiter.core.DraftLine
import dev.nuagemagique.pilipos.waiter.core.DraftState
import dev.nuagemagique.pilipos.waiter.core.DraftView
import dev.nuagemagique.pilipos.waiter.core.HandheldClientInterface
import dev.nuagemagique.pilipos.waiter.core.HandheldException
import dev.nuagemagique.pilipos.waiter.core.MenuView
import dev.nuagemagique.pilipos.waiter.core.NewLine
import dev.nuagemagique.pilipos.waiter.core.OrderLineView
import dev.nuagemagique.pilipos.waiter.core.OrderView
import dev.nuagemagique.pilipos.waiter.core.PaymentStep
import dev.nuagemagique.pilipos.waiter.core.PaymentView
import dev.nuagemagique.pilipos.waiter.core.Phase
import dev.nuagemagique.pilipos.waiter.core.PrintJob
import dev.nuagemagique.pilipos.waiter.core.PrintKind
import dev.nuagemagique.pilipos.waiter.core.PrintState
import dev.nuagemagique.pilipos.waiter.core.SendView
import dev.nuagemagique.pilipos.waiter.core.SlipState
import dev.nuagemagique.pilipos.waiter.core.StaffMember
import dev.nuagemagique.pilipos.waiter.core.StatusView
import dev.nuagemagique.pilipos.waiter.core.TableView
import dev.nuagemagique.pilipos.waiter.core.TablesView
import dev.nuagemagique.pilipos.waiter.core.UserView
import kotlinx.coroutines.channels.Channel

/**
 * The client core of the tests. Its payments follow the rules of the real one: a launch is allowed once, from
 * `ReadyToLaunch` only, and a restart keeps everything it wrote down.
 */
@Suppress("TooManyFunctions")
class FakeClient : HandheldClientInterface {
    val events = Channel<ClientEvent>(Channel.UNLIMITED)
    var phase: Phase = Phase.LoggedOut(Samples.TILL)
    var status: StatusView = Samples.status()
    var plan: TablesView = Samples.plan()
    var order: OrderView? = Samples.sentOrder()
    var draft: DraftView = Samples.emptyDraft()
    var pin = "1234"

    val payments = LinkedHashMap<String, PaymentView>()
    val jobs = LinkedHashMap<String, PrintJob>()

    /** The names of the calls that change something, in their order. */
    val calls = mutableListOf<String>()

    /** What `payment_start` refuses with. */
    var startError: HandheldException? = null

    /** The till printed the original already. */
    var printedAtTill = false

    /** The next answers that the disk refuses. */
    var failedAnswers = 0

    /** The till closed the payment before it was launched. */
    var tooOld = false

    /** What the till makes of an answer of the payment app. */
    var result: (Map<String, String>?) -> PaymentStep = { if (it == null) PaymentStep.NeedsRecovery else PaymentStep.Signed }

    val launches get() = calls.count { it == "launch" }
    val answers = mutableListOf<Map<String, String>?>()

    override suspend fun nextEvent(): ClientEvent = events.receive()

    override fun phase(): Phase = phase

    override suspend fun status(): StatusView = status

    override suspend fun staff(): List<StaffMember> = Samples.staff()

    override suspend fun login(
        staffId: String,
        pin: String,
    ): UserView {
        if (pin != this.pin) throw HandheldException.Server(Samples.error("pin_invalid"))
        return Samples.mei().also { phase = Phase.LoggedIn(it) }
    }

    override suspend fun logout() {
        calls += "logout"
        phase = Phase.LoggedOut(Samples.TILL)
    }

    override suspend fun pair(
        qrText: String,
        typedHardwareId: String?,
    ) {
        phase = Phase.LoggedOut(Samples.TILL)
    }

    override suspend fun forgetTill() {
        phase = Phase.Unpaired
    }

    override fun shutdown() = Unit

    override suspend fun tables(): TablesView = plan

    override suspend fun menu(): MenuView = Samples.menu()

    override suspend fun table(number: Int): TableView =
        TableView(
            card = plan.tables.first { it.number == number },
            order = order?.takeIf { it.tableNumber == number },
            draft = draft.copy(table = number),
            tableEstimateCents = (order?.takeIf { it.tableNumber == number }?.totalCents ?: 0) + draft.estimateCents,
            payment = payments.values.firstOrNull { it.table == number && it.step in Unfinished },
            stale = false,
        )

    override fun draft(table: Int): DraftView = draft

    override fun draftAdd(
        table: Int,
        line: NewLine,
    ): DraftView {
        val entry = Samples.product(line.productId)
        val old = draft.lines.firstOrNull { it.productId == line.productId && it.note == line.note }
        val quantity = line.quantity + (old?.quantity ?: 0)
        val next = Samples.draftLine(line.productId.toString(), entry, quantity, line.note)
        return edited(draft.lines.filterNot { it === old } + next)
    }

    override fun draftClear(table: Int) {
        edited(emptyList())
    }

    override fun draftSetNote(
        table: Int,
        lineKey: String,
        note: String?,
    ): DraftView = edited(draft.lines.map { if (it.key == lineKey) it.copy(note = note) else it })

    override fun draftSetQuantity(
        table: Int,
        lineKey: String,
        quantity: Int,
    ): DraftView =
        edited(
            draft.lines.mapNotNull {
                if (it.key != lineKey) {
                    it
                } else {
                    it.copy(quantity = quantity, totalCents = it.totalCents / it.quantity * quantity).takeIf { quantity > 0 }
                }
            },
        )

    private fun edited(lines: List<DraftLine>): DraftView =
        draft.copy(lines = lines, estimateCents = lines.sumOf { it.totalCents }).also { draft = it }

    override suspend fun draftSend(table: Int): SendView {
        calls += "send"
        val before = order?.lines.orEmpty()
        val lines =
            before +
                draft.lines.mapIndexed { i, line ->
                    OrderLineView(
                        (before.size + i + 1).toLong(),
                        line.productId,
                        line.names.name,
                        line.quantity,
                        emptyList(),
                        line.note,
                        line.totalCents,
                    )
                }
        val sent = Samples.order(lines)
        order = sent
        draft = Samples.emptyDraft()
        return SendView(sent, registered = true, pending = null, kitchenSlip = SlipState.PRINTED)
    }

    override suspend fun draftUnlock(table: Int): DraftView = draft.copy(state = DraftState.EDITING).also { draft = it }

    override suspend fun preBill(orderId: Long): PrintJob {
        calls += "bill"
        return job("bill-1", PrintKind.PRE_BILL)
    }

    fun job(
        id: String,
        kind: PrintKind = PrintKind.VAT_TICKET,
        state: PrintState = PrintState.WAITING,
    ): PrintJob = Samples.job(id, kind, state).also { jobs[id] = it }

    override suspend fun paymentStart(
        orderId: Long,
        expectedCents: Long,
    ): PaymentView {
        calls += "start"
        startError?.let { throw it }
        check(payments.values.none { it.step in Unfinished }) { "a second payment for the same order" }
        return keep(Samples.payment(PaymentStep.ReadyToLaunch, "PAY-${payments.size + 1}", expectedCents))
    }

    override suspend fun paymentLaunch(reference: String): AppLaunch {
        if (payments.getValue(reference).step != PaymentStep.ReadyToLaunch) throw HandheldException.Local("payment_state")
        calls += "launch"
        if (tooOld) {
            keep(payments.getValue(reference).copy(step = PaymentStep.Reporting(false)))
            throw HandheldException.Local("payment_void")
        }
        keep(payments.getValue(reference).copy(step = PaymentStep.InPaymentApp))
        return Samples.launch("charge", reference)
    }

    override fun paymentRecover(reference: String): AppLaunch {
        calls += "recover"
        return Samples.launch("recover", reference)
    }

    override suspend fun paymentAnswer(
        reference: String,
        extras: Map<String, String>?,
    ): PaymentView {
        if (failedAnswers > 0) {
            failedAnswers--
            throw HandheldException.Local("storage")
        }
        calls += "answer"
        answers += extras
        return moved(reference, extras)
    }

    override suspend fun paymentNotOpened(reference: String): PaymentView {
        calls += "not_opened"
        return moved(reference, null)
    }

    private fun moved(
        reference: String,
        extras: Map<String, String>?,
    ): PaymentView {
        val step = result(extras)
        val job = if (step == PaymentStep.Signed) job("ticket-$reference").id else null
        return keep(payments.getValue(reference).copy(step = step, ticketJob = job))
    }

    override suspend fun paymentGiveUp(reference: String): PaymentView {
        calls += "give_up"
        return keep(payments.getValue(reference).copy(step = PaymentStep.NotCharged))
    }

    override fun payment(reference: String): PaymentView = payments.getValue(reference)

    override fun openPayments(): List<PaymentView> = payments.values.filter { it.step in Unfinished }

    fun keep(view: PaymentView): PaymentView = view.also { payments[it.reference] = it }

    /** The process ends: what was in the payment app has to be asked for. */
    fun restart() {
        payments.values.filter { it.step == PaymentStep.InPaymentApp }.forEach { keep(it.copy(step = PaymentStep.NeedsRecovery)) }
    }

    override fun printJobs(): List<PrintJob> = jobs.values.toList()

    override suspend fun printStarting(jobId: String) {
        calls += "print_starting"
        if (printedAtTill) {
            jobs -= jobId
            throw HandheldException.Local("print_already_done")
        }
        jobs[jobId] = jobs.getValue(jobId).copy(state = PrintState.UNSURE)
    }

    override fun printDone(jobId: String) {
        calls += "print_done"
        jobs -= jobId
    }

    override fun printFailed(
        jobId: String,
        code: String,
    ) {
        calls += "print_failed"
        jobs[jobId] = jobs.getValue(jobId).copy(state = PrintState.WAITING)
    }

    private companion object {
        val Unfinished =
            setOf(
                PaymentStep.Requested,
                PaymentStep.ReadyToLaunch,
                PaymentStep.InPaymentApp,
                PaymentStep.NeedsRecovery,
                PaymentStep.Reporting(true),
                PaymentStep.WaitingForSale,
                PaymentStep.Unknown,
                PaymentStep.FinishAtTill,
            )
    }
}
