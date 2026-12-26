package dev.nuagemagique.pilipos.feature.webshop

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.engine.EngineFixture
import io.mockk.coEvery
import io.mockk.coVerify
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import uniffi.pos_ffi.WebshopOrderSummary

/**
 * Two taps at the same place (seen on the till, 2026-12-25): after the first one the board moves and another button is
 * under the finger. The second tap must do nothing; the same tap a second later must work.
 */
@OptIn(ExperimentalCoroutinesApi::class)
@Suppress("TooManyFunctions")
@RunWith(RobolectricTestRunner::class)
class WebshopDoubleTapTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    /** The board over [orders] on the virtual clock, open for a while. */
    private suspend fun TestScope.board(vararg orders: WebshopOrderSummary): WebshopRig {
        val f = webshopFixture(tmp.root, orders.toList())
        coEvery { f.engine.webshopAcceptOrder(any()) } returns accepted()
        coEvery { f.engine.webshopRejectOrder(any(), any()) } returns Unit
        coEvery { f.engine.webshopRefundOrder(any()) } returns sale()
        coEvery { f.engine.webshopCompleteOrder(any()) } returns Unit
        coEvery { f.engine.webshopCloseCancelledOrder(any()) } returns sale()
        coEvery { f.engine.hubrisePatchOrderStatus(any()) } returns Unit
        coEvery { f.engine.hubriseSetConfirmedTime(any()) } returns Unit
        coEvery { f.engine.printWebshopKitchen(any()) } returns Unit
        val r = startWebshop(f, context, uptime = { testScheduler.currentTime })
        r.login()
        aSecondLater()
        return r
    }

    private fun EngineFixture.nowLists(vararg orders: WebshopOrderSummary) {
        coEvery { engine.hubriseListWebshopOrders() } returns orders.toList()
    }

    private fun TestScope.sameFinger() {
        runCurrent()
        advanceTimeBy(DOUBLE_TAP_MS)
        runCurrent()
    }

    private fun TestScope.aSecondLater() {
        runCurrent()
        advanceTimeBy(1_000)
        runCurrent()
    }

    private fun new(id: Long) = webshopOrder(id)

    private fun kitchen(id: Long) =
        webshopOrder(id, hubrise = "accepted", fiscal = "signed_n").copy(delayChoices = listOf(15L), canCancel = true)

    private fun ready(
        id: Long,
        fiscal: String = "signed_n",
    ) = webshopOrder(id, hubrise = "awaiting_collection", fiscal = fiscal)

    private fun cancelled(
        id: Long,
        fiscal: String,
    ) = webshopOrder(id, hubrise = "cancelled", fiscal = fiscal)

    @Test
    fun aDoubleTapOnAccepterNeverAcceptsTheNextOrder() =
        runTest {
            val r = board(new(1), new(2))
            r.f.nowLists(kitchen(1), new(2))

            r.model.primary(r.order(1))
            sameFinger()
            r.model.primary(r.order(2))
            sameFinger()

            coVerify(exactly = 1) { r.f.engine.webshopAcceptOrder(any()) }
            coVerify(exactly = 1) { r.f.engine.webshopAcceptOrder(match { it.orderId == 1L }) }
        }

    @Test
    fun aTapOnAnotherOrderASecondLaterWorks() =
        runTest {
            val r = board(new(1), new(2))
            r.f.nowLists(kitchen(1), new(2))

            r.model.primary(r.order(1))
            aSecondLater()
            r.model.primary(r.order(2))
            runCurrent()

            coVerify(exactly = 1) { r.f.engine.webshopAcceptOrder(match { it.orderId == 2L }) }
        }

    @Test
    fun aDoubleTapOnCommencerDoesNotSayTheOrderIsReady() =
        runTest {
            val r = board(kitchen(1))
            r.f.nowLists(webshopOrder(1, hubrise = "in_preparation", fiscal = "signed_n"))

            r.model.primary(r.order(1))
            sameFinger()
            r.model.primary(r.order(1))
            sameFinger()

            coVerify(exactly = 1) { r.f.engine.hubrisePatchOrderStatus(any()) }
            coVerify(exactly = 0) { r.f.engine.hubrisePatchOrderStatus(match { it.newStatus == "awaiting_collection" }) }

            aSecondLater()
            r.model.primary(r.order(1))
            runCurrent()
            coVerify(exactly = 1) { r.f.engine.hubrisePatchOrderStatus(match { it.newStatus == "awaiting_collection" }) }
        }

    @Test
    fun aTapRightAfterASlowActionMovedTheBoardIsIgnored() =
        runTest {
            val r = board(new(1), new(2))
            coEvery { r.f.engine.webshopAcceptOrder(any()) } coAnswers {
                delay(3_000)
                r.f.nowLists(kitchen(1), new(2))
                accepted()
            }

            r.model.primary(r.order(1))
            advanceTimeBy(2_000)
            // The FDM still signs: neither another order nor its refusal.
            r.model.primary(r.order(2))
            r.model.askReject(r.order(2))
            assertNull(r.state.dialog)
            advanceTimeBy(1_100)
            runCurrent()
            // The board moved 100 ms ago.
            r.model.primary(r.order(2))
            runCurrent()
            coVerify(exactly = 1) { r.f.engine.webshopAcceptOrder(any()) }

            aSecondLater()
            r.model.primary(r.order(2))
            runCurrent()
            coVerify(exactly = 2) { r.f.engine.webshopAcceptOrder(any()) }
        }

    @Test
    fun aDoubleTapOnRefuserOnlyOpensItsDialog() =
        runTest {
            val r = board(new(1), new(2))

            r.model.askReject(r.order(1))
            sameFinger()
            // What may lie under the finger now: a reason, the scrim, or nothing.
            r.model.pickRejectReason(RejectReason.CLOSED)
            r.model.dismissDialog()
            assertEquals(WebshopDialog.RejectConfirm(1L), r.state.dialog)
        }

    @Test
    fun aDoubleTapOnTheConfirmationOfARefusalLeavesTheBoardBelowAlone() =
        runTest {
            val r = board(new(1), new(2))
            r.f.nowLists(new(2))
            r.model.askReject(r.order(1))
            aSecondLater()
            r.model.pickRejectReason(RejectReason.CLOSED)
            r.model.confirmReject()
            sameFinger()
            r.model.primary(r.order(2))
            sameFinger()

            coVerify(exactly = 1) { r.f.engine.webshopRejectOrder(1L, "closed") }
            coVerify(exactly = 0) { r.f.engine.webshopAcceptOrder(any()) }
        }

    @Test
    fun aDoubleTapOnRetourLeavesTheBoardBelowAlone() =
        runTest {
            val r = board(new(1), new(2))
            r.model.askReject(r.order(1))
            aSecondLater()
            r.model.dismissDialog()
            sameFinger()
            r.model.primary(r.order(2))
            sameFinger()

            assertNull(r.state.dialog)
            coVerify(exactly = 0) { r.f.engine.webshopAcceptOrder(any()) }
        }

    @Test
    fun aDoubleTapOnRembourserAsksAndSignsNothing() =
        runTest {
            val r = board(cancelled(1, "refund_pending"), new(2))

            r.model.primary(r.order(1))
            sameFinger()
            // The red button of the confirmation may lie under the finger.
            r.model.confirmRefund()
            sameFinger()

            assertEquals(WebshopDialog.RefundConfirm(1L), r.state.dialog)
            coVerify(exactly = 0) { r.f.engine.webshopRefundOrder(any()) }

            aSecondLater()
            r.model.confirmRefund()
            sameFinger()
            r.model.primary(r.order(2))
            sameFinger()
            coVerify(exactly = 1) { r.f.engine.webshopRefundOrder(match { it.orderId == 1L }) }
            coVerify(exactly = 0) { r.f.engine.webshopAcceptOrder(any()) }
        }

    @Test
    fun aDoubleTapOnTerminerNeverFinishesTheNextOrder() =
        runTest {
            val r = board(ready(1), ready(2))
            r.f.nowLists(ready(2))

            r.model.primary(r.order(1))
            sameFinger()
            r.model.primary(r.order(2))
            sameFinger()

            coVerify(exactly = 1) { r.f.engine.webshopCompleteOrder(any()) }
        }

    @Test
    fun aDoubleTapOnCloturerNeverTouchesTheNextOrder() =
        runTest {
            val r = board(cancelled(1, "cancel_pending"), new(2))
            r.f.nowLists(new(2))

            r.model.primary(r.order(1))
            sameFinger()
            r.model.primary(r.order(2))
            sameFinger()

            coVerify(exactly = 1) { r.f.engine.webshopCloseCancelledOrder(1L) }
            coVerify(exactly = 0) { r.f.engine.webshopAcceptOrder(any()) }
        }

    @Test
    fun aDoubleTapOnCarteOrEspecesOpensOneCheckout() =
        runTest {
            val r = board(ready(1, "signed_p"), ready(2, "signed_p"))

            r.model.collectCard(r.order(1))
            sameFinger()
            r.model.collectCard(r.order(1))
            aSecondLater()
            r.model.primary(r.order(2))
            sameFinger()
            r.model.primary(r.order(2))
            runCurrent()

            assertEquals(
                listOf<WebshopEffect>(WebshopEffect.OpenCheckout(1L, card = true), WebshopEffect.OpenCheckout(2L, card = false)),
                r.effects,
            )
        }

    @Test
    fun aDoubleTapOnAnnulerOnlyAsksForTheReason() =
        runTest {
            val r = board(kitchen(1))

            r.model.askCancel(r.order(1))
            sameFinger()
            // A reason or the red button may lie under the finger.
            r.model.pickCancelReason(CancelReason.CLOSED)
            r.model.confirmCancel()
            sameFinger()
            assertEquals(WebshopDialog.Cancel(1L), r.state.dialog)

            aSecondLater()
            r.model.pickCancelReason(CancelReason.CLOSED)
            r.model.confirmCancel()
            assertEquals(WebshopDialog.Cancel(1L, CancelReason.CLOSED, askingPin = true), r.state.dialog)
            coVerify(exactly = 0) { r.f.engine.webshopCancelOrder(any()) }
        }

    @Test
    fun aDoubleTapOnRetarderPromisesNoNewTime() =
        runTest {
            val r = board(kitchen(1))

            r.model.askDelay(r.order(1))
            sameFinger()
            r.model.delayOrder(15)
            sameFinger()

            coVerify(exactly = 0) { r.f.engine.hubriseSetConfirmedTime(any()) }
            assertEquals(WebshopDialog.Delay(1L), r.state.dialog)
        }

    @Test
    fun aDoubleTapOnATicketButtonLeavesTheBoardBelowAlone() =
        runTest {
            val r = board(kitchen(1), kitchen(2))
            r.model.askReprint(r.order(1))
            aSecondLater()

            r.model.printKitchen()
            sameFinger()
            r.model.primary(r.order(2))
            sameFinger()

            coVerify(exactly = 1) { r.f.engine.printWebshopKitchen(1L) }
            coVerify(exactly = 0) { r.f.engine.hubrisePatchOrderStatus(any()) }
        }

    @Test
    fun aDoubleTapOnReimprimerPrintsNothing() =
        runTest {
            val r = board(kitchen(1), kitchen(2))

            r.model.askReprint(r.order(1))
            sameFinger()
            // What may lie under the finger now: a ticket, "Retour" or the scrim.
            r.model.printKitchen()
            r.model.printCustomer()
            r.model.dismissDialog()
            sameFinger()

            coVerify(exactly = 0) { r.f.engine.printWebshopKitchen(any()) }
            coVerify(exactly = 0) { r.f.engine.printWebshopCustomer(any()) }
            assertEquals(WebshopDialog.Reprint(1L), r.state.dialog)
        }

    @Test
    fun aTapJustAfterAnEventMovedTheCardsIsIgnored() =
        runTest {
            val r = board(kitchen(1))
            // A more urgent order lands above: its button is where the finger was going.
            val urgent = webshopOrder(2, hubrise = "accepted", fiscal = "signed_n", confirmed = "2026-10-09T10:31:00Z")
            r.f.nowLists(kitchen(1), urgent)
            r.store.fetchOrders()
            runCurrent()

            r.model.primary(r.order(2))
            runCurrent()
            coVerify(exactly = 0) { r.f.engine.hubrisePatchOrderStatus(any()) }

            aSecondLater()
            r.model.primary(r.order(2))
            runCurrent()
            coVerify(exactly = 1) { r.f.engine.hubrisePatchOrderStatus(match { it.hubriseOrderId == "h2" }) }
        }

    private companion object {
        /** The time between the two taps of the trial on the till. */
        const val DOUBLE_TAP_MS = 300L
    }
}
