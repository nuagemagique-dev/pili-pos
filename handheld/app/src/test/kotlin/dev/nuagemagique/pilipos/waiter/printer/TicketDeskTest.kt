package dev.nuagemagique.pilipos.waiter.printer

import dev.nuagemagique.pilipos.waiter.FakePrinter
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.Rig
import dev.nuagemagique.pilipos.waiter.Samples
import dev.nuagemagique.pilipos.waiter.core.PrintKind
import dev.nuagemagique.pilipos.waiter.core.PrintState
import dev.nuagemagique.pilipos.waiter.core.SlipState
import dev.nuagemagique.pilipos.waiter.i18n.UiText
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class TicketDeskTest {
    private val rig = Rig()
    private val desk get() = rig.tickets
    private val paper get() = rig.printer.papers.size

    private fun ticket(state: PrintState = PrintState.WAITING) {
        rig.client.job("t1", state = state)
        rig.begin()
    }

    @Test
    fun `a ticket is written down, printed and leaves after three seconds`() {
        ticket()
        desk.showTicket("t1", Samples.LABEL, Samples.TOTAL)
        rig.settle()
        assertTrue(desk.ticket.value!!.printed)
        assertEquals(listOf("print_starting", "print_done"), rig.client.calls)
        rig.after(2_900)
        assertTrue(desk.ticket.value != null)
        rig.after(200)
        assertNull(desk.ticket.value)
    }

    @Test
    fun `no paper touches nothing and prints after a new try`() {
        ticket()
        rig.printer.state = PrinterState.NO_PAPER
        desk.showTicket("t1", Samples.LABEL, Samples.TOTAL)
        rig.settle()
        assertEquals(
            "print_no_paper",
            desk.ticket.value!!
                .problem!!
                .code,
        )
        assertEquals(emptyList<String>(), rig.client.calls)
        assertEquals(1, desk.toPrint.value.size)
        rig.printer.state = PrinterState.READY
        repeat(5) { desk.printAgain() }
        rig.settle()
        assertEquals(1, paper)
        assertEquals(0, desk.toPrint.value.size)
    }

    @Test
    fun `a print cut short is a question, not a second ticket`() {
        ticket()
        rig.printer.outcome = PrintOutcome.UNKNOWN
        desk.showTicket("t1", Samples.LABEL, Samples.TOTAL)
        rig.settle()
        assertEquals("t1", desk.unsure.value!!.id)
        assertNull(desk.ticket.value)
        desk.printQuietly("t1")
        rig.settle()
        assertEquals("nothing prints before the answer", 1, paper)
        desk.answer(cameOut = true)
        rig.settle()
        assertNull(desk.unsure.value)
        assertFalse(rig.client.jobs.containsKey("t1"))
    }

    @Test
    fun `a ticket that did not come out prints again`() {
        ticket(PrintState.UNSURE)
        assertEquals("t1", desk.unsure.value!!.id)
        desk.answer(cameOut = false)
        rig.settle()
        assertEquals(1, paper)
        assertTrue(rig.client.jobs.isEmpty())
    }

    @Test
    fun `a job that is gone is not printed again`() {
        rig.begin()
        desk.showTicket("gone", Samples.LABEL, Samples.TOTAL)
        rig.settle()
        assertEquals(0, paper)
        assertTrue(desk.ticket.value!!.printed)
    }

    @Test
    fun `a ticket the till printed already is not printed again`() {
        ticket()
        rig.client.printedAtTill = true
        desk.showTicket("t1", Samples.LABEL, Samples.TOTAL)
        rig.settle()
        assertEquals(0, paper)
        assertNull(desk.ticket.value)
        assertTrue(desk.toPrint.value.isEmpty())
        assertEquals(
            UiText(R.string.hh_err_print_already_done),
            rig.toasts.toast.value!!
                .text,
        )
    }

    @Test
    fun `a bill says when its new lines have no kitchen slip`() {
        rig.begin()
        val job = rig.client.job("b1", PrintKind.PRE_BILL).copy(kitchenSlip = SlipState.NO_PRINTER)
        desk.showBill(job)
        rig.settle()
        val toast = rig.toasts.toast.value!!
        assertEquals(UiText(R.string.hh_bill_no_printer, Samples.LABEL), toast.text)
        assertTrue(toast.error)
        assertNull(desk.ticket.value)
    }

    @Test
    fun `a broken printer leaves the ticket for later`() {
        val broken = Rig(printer = FakePrinter().apply { outcome = PrintOutcome.NOTHING_SENT })
        broken.client.job("t1")
        broken.begin()
        broken.tickets.showTicket("t1", Samples.LABEL, Samples.TOTAL)
        broken.settle()
        broken.tickets.leave()
        assertNull(broken.tickets.ticket.value)
        assertEquals(1, broken.tickets.toPrint.value.size)
        broken.tickets.showWaiting()
        broken.settle()
        assertEquals(
            "print_unavailable",
            broken.tickets.ticket.value!!
                .problem!!
                .code,
        )
    }
}
