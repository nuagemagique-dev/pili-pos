package dev.nuagemagique.pilipos.waiter.payment

import dev.nuagemagique.pilipos.waiter.FakeClient
import dev.nuagemagique.pilipos.waiter.Rig
import dev.nuagemagique.pilipos.waiter.Samples
import dev.nuagemagique.pilipos.waiter.core.ClientEvent
import dev.nuagemagique.pilipos.waiter.core.HandheldException
import dev.nuagemagique.pilipos.waiter.core.PaymentStep
import dev.nuagemagique.pilipos.waiter.core.Provider
import dev.nuagemagique.pilipos.waiter.nav.Place
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

private val Request = ChargeRequest(Samples.TABLE, Samples.LABEL, Samples.ORDER, Samples.TOTAL, articles = 7)
private val Approved = mapOf("SIM_RESULT" to "approved")

class PaymentControllerTest {
    private val rig = Rig()
    private val client get() = rig.client
    private val state get() = rig.payments.payment.value
    private val frame get() = state?.frame

    private fun charge(on: Rig = rig) {
        on.begin()
        on.navigator.go(Place.Order(Samples.TABLE))
        on.payments.confirm(Request)
        on.payments.charge()
        on.settle()
    }

    @Test
    fun `the confirmation asks the till nothing`() {
        rig.begin()
        rig.payments.confirm(Request)
        assertEquals(PaymentFrame.CONFIRM, frame)
        assertEquals(emptyList<String>(), client.calls)
    }

    @Test
    fun `a charge opens exactly the intent of the core`() {
        charge()
        assertEquals(PaymentFrame.IN_APP, frame)
        assertEquals(listOf(Samples.launch("charge", "PAY-1")), rig.host.opened)
    }

    @Test
    fun `an approved payment goes to the ticket once`() {
        charge()
        rig.answer(Approved)
        assertNull(state)
        assertEquals(listOf<Map<String, String>?>(Approved), client.answers)
        assertEquals(1, rig.printer.papers.size)
        assertTrue(
            rig.tickets.ticket.value!!
                .printed,
        )
        assertEquals(Place.Tables, rig.navigator.place.value)
        // The event of the same payment comes after its answer.
        rig.event(ClientEvent.PaymentChanged("PAY-1"))
        assertNull(state)
        assertEquals(1, rig.printer.papers.size)
    }

    @Test
    fun `ten taps launch once`() {
        rig.begin()
        rig.payments.confirm(Request)
        repeat(10) { rig.payments.charge() }
        rig.settle()
        repeat(10) { rig.payments.charge() }
        rig.settle()
        assertEquals(1, client.launches)
        assertEquals(1, client.calls.count { it == "start" })
        assertEquals(1, rig.host.opened.size)
    }

    @Test
    fun `back does nothing from the charge to its result`() {
        charge()
        rig.payments.close()
        rig.settle()
        assertEquals(PaymentFrame.IN_APP, frame)
        client.result = { PaymentStep.Reporting(true) }
        rig.answer(Approved)
        rig.payments.close()
        assertEquals(PaymentFrame.REPORTING, frame)
        rig.after(60_000)
        rig.payments.close()
        assertNull(state)
        assertEquals(
            listOf("PAY-1"),
            rig.payments.unfinished.value
                .map { it.reference },
        )
    }

    @Test
    fun `nothing is started when the payment app is missing`() {
        val bare = Rig(installed = false)
        charge(bare)
        assertEquals(
            "payment_app_missing",
            bare.payments.payment.value!!
                .error!!
                .code,
        )
        assertEquals(
            PaymentFrame.CONFIRM,
            bare.payments.payment.value!!
                .frame,
        )
        assertEquals(emptyList<String>(), bare.client.calls)
    }

    @Test
    fun `nothing is started when the till has no payment app chosen`() {
        client.status = Samples.status(Provider.NONE)
        charge()
        assertEquals("payment_disabled", state!!.error!!.code)
        assertEquals(emptyList<String>(), client.calls)
    }

    @Test
    fun `a new amount is shown and needs a new tap`() {
        client.startError = HandheldException.Server(Samples.error("amount_changed", "amount" to "4910"))
        charge()
        assertEquals(4910L, state!!.request.amountCents)
        assertEquals(0, client.launches)
        client.startError = null
        rig.payments.charge()
        rig.settle()
        assertEquals(1, client.launches)
        assertEquals(4910L, client.payments.getValue("PAY-1").amountCents)
    }

    @Test
    fun `a declined card may be tried again, with a new payment`() {
        client.result = { PaymentStep.Declined }
        charge()
        rig.answer(mapOf("SIM_RESULT" to "declined"))
        assertEquals(PaymentFrame.REFUSED, frame)
        rig.payments.charge()
        assertEquals("the button of a refusal does not charge by itself", 1, client.launches)
        rig.payments.retry()
        assertEquals(PaymentFrame.CONFIRM, frame)
        rig.payments.charge()
        rig.settle()
        assertEquals(listOf("PAY-1", "PAY-2"), client.payments.keys.toList())
        assertEquals(2, client.launches)
    }

    @Test
    fun `an unknown payment is checked, never charged again`() {
        client.result = { PaymentStep.Unknown }
        charge()
        rig.answer(null)
        assertEquals(PaymentFrame.UNKNOWN, frame)
        rig.payments.charge()
        rig.payments.retry()
        rig.settle()
        assertEquals(PaymentFrame.UNKNOWN, frame)
        repeat(3) { rig.payments.check() }
        rig.settle()
        assertEquals(1, client.launches)
        assertEquals(1, client.calls.count { it == "recover" })
        rig.answer(emptyMap())
        assertEquals(PaymentFrame.UNKNOWN, frame)
        assertNotNull(state!!.checkedAt)
    }

    @Test
    fun `an activity that comes back without an answer tells the core`() {
        charge()
        rig.launcher.paused(rig.host)
        rig.launcher.resumed(rig.host)
        rig.after(1_000)
        assertEquals(0, client.answers.size)
        client.result = { PaymentStep.Unknown }
        rig.after(1_000)
        assertEquals(listOf<Map<String, String>?>(null), client.answers)
        assertEquals(PaymentFrame.UNKNOWN, frame)
    }

    @Test
    fun `the answer waits for as long as the payment app is in front`() {
        charge()
        rig.launcher.paused(rig.host)
        rig.after(600_000)
        assertEquals(0, client.answers.size)
        rig.launcher.resumed(rig.host)
        rig.after(100)
        rig.answer(Approved)
        rig.after(10_000)
        assertEquals(listOf<Map<String, String>?>(Approved), client.answers)
    }

    @Test
    fun `an answer counts once`() {
        charge()
        rig.answer(Approved)
        rig.launcher.answer(mapOf("SIM_RESULT" to "declined"))
        rig.settle()
        assertEquals(listOf<Map<String, String>?>(Approved), client.answers)
    }

    @Test
    fun `a disk that fails twice does not lose the answer`() {
        charge()
        client.failedAnswers = 2
        rig.answer(Approved)
        rig.after(2_000)
        assertEquals(listOf<Map<String, String>?>(Approved), client.answers)
        assertNull(state)
    }

    @Test
    fun `an app that cannot be opened is a payment without an answer`() {
        rig.begin()
        rig.host.finds = false
        client.result = { PaymentStep.Unknown }
        rig.payments.confirm(Request)
        rig.payments.charge()
        rig.settle()
        assertEquals(listOf("start", "launch", "not_opened"), client.calls)
        assertEquals(emptyList<Map<String, String>?>(), client.answers)
        assertEquals(PaymentFrame.UNKNOWN, frame)
    }

    @Test
    fun `a payment too old to be launched can be left while the till is away`() {
        client.tooOld = true
        charge()
        assertEquals(PaymentFrame.REPORTING, frame)
        assertEquals(emptyList<Any>(), rig.host.opened)
        rig.payments.close()
        rig.settle()
        assertNull(state)
    }

    @Test
    fun `an answer the disk refuses is kept for the button, which never charges`() {
        charge()
        client.failedAnswers = 4
        rig.answer(Approved)
        rig.after(5_000)
        assertEquals(PaymentFrame.UNKNOWN, frame)
        assertEquals("storage", state!!.error!!.code)
        rig.payments.charge()
        rig.payments.retry()
        rig.settle()
        assertEquals(1, client.launches)
        rig.payments.check()
        rig.settle()
        assertEquals("the answer itself, not a second question", listOf<Map<String, String>?>(Approved), client.answers)
        assertEquals(1, rig.host.opened.size)
        assertEquals(1, client.launches)
        assertNull(state)
    }

    @Test
    fun `a payment left with a disk error is handed over when it is shown again`() {
        charge()
        client.failedAnswers = 4
        rig.answer(Approved)
        rig.after(5_000)
        rig.payments.close()
        rig.settle()
        assertNull(state)
        assertEquals("never given up", listOf("start", "launch"), client.calls)
        rig.payments.show("PAY-1")
        rig.settle()
        assertEquals(listOf<Map<String, String>?>(Approved), client.answers)
        assertEquals(1, rig.host.opened.size)
    }

    @Test
    fun `a payment that is ready is not charged by looking at it`() {
        rig.begin()
        client.keep(Samples.payment(PaymentStep.ReadyToLaunch))
        rig.event(ClientEvent.PaymentChanged("PAY-1"))
        rig.payments.show("PAY-1")
        rig.settle()
        assertEquals(PaymentFrame.CONFIRM, frame)
        assertEquals(0, client.launches)
    }

    @Test
    fun `a launch waits for the activity`() {
        rig.begin()
        rig.launcher.paused(rig.host)
        rig.payments.confirm(Request)
        rig.payments.charge()
        rig.settle()
        assertEquals("nothing is written down as launched", 0, client.launches)
        rig.launcher.resumed(rig.host)
        rig.settle()
        assertEquals(1, client.launches)
        assertEquals(1, rig.host.opened.size)
    }

    @Test
    fun `a process that ended during the payment asks, and does not charge`() {
        charge()
        client.restart()
        client.result = { PaymentStep.Declined }
        val second = Rig(client).begin()
        assertEquals(listOf(Samples.launch("recover", "PAY-1")), second.host.opened)
        assertEquals(1, client.launches)
        second.answer(mapOf("SIM_RESULT" to "declined"))
        assertEquals(
            PaymentFrame.REFUSED,
            second.payments.payment.value!!
                .frame,
        )
    }

    @Test
    fun `a payment confirmed by the till later leaves its screen`() {
        client.result = { PaymentStep.WaitingForSale }
        charge()
        rig.answer(Approved)
        assertEquals(PaymentFrame.WAITING, frame)
        client.keep(client.payment("PAY-1").copy(step = PaymentStep.Signed, ticketJob = client.job("late").id))
        rig.event(ClientEvent.PaymentChanged("PAY-1"))
        assertNull(state)
        assertEquals(1, rig.printer.papers.size)
        assertFalse(client.jobs.containsKey("late"))
    }

    @Test
    fun `the rest of a bill is a new payment of the amount of the till`() {
        client.result = { PaymentStep.Remaining(780) }
        charge()
        rig.answer(Approved)
        assertEquals(PaymentFrame.REMAINING, frame)
        rig.payments.charge()
        rig.settle()
        assertEquals(780L, client.payments.getValue("PAY-2").amountCents)
    }

    @Test
    fun `a request the till never confirmed is given up`() {
        client.keep(Samples.payment(PaymentStep.Requested, message = Samples.error("offline")))
        rig.begin()
        assertEquals(PaymentFrame.CONFIRM, frame)
        assertEquals("offline", state!!.error!!.code)
        rig.payments.close()
        rig.settle()
        assertEquals(listOf("give_up"), client.calls)
        assertNull(state)
    }

    @Test
    fun `the fake core refuses a second launch like the real one`() =
        runTest {
            val core = FakeClient()
            core.keep(Samples.payment(PaymentStep.ReadyToLaunch))
            core.paymentLaunch("PAY-1")
            assertTrue(runCatching { core.paymentLaunch("PAY-1") }.exceptionOrNull() is HandheldException.Local)
        }
}
