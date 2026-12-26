package dev.nuagemagique.pilipos.feature.checkout

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.ui.input.unhurried
import io.mockk.coEvery
import io.mockk.coVerify
import io.mockk.slot
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import uniffi.pos_ffi.LeaveReason
import uniffi.pos_ffi.PaymentMethod
import uniffi.pos_ffi.PaymentPart
import uniffi.pos_ffi.SlipOutcome

/**
 * A guest of one table paid their share, then the till served another table (2026-12-26: the share was forgotten as
 * soon as the other table paid, so it could have been charged again).
 */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class SharesOfTwoTablesTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    /** Table A (60,00) with one share of 30,00 taken by card, left for the tables. */
    private suspend fun TestScope.shareTakenAtTableA(): CheckoutRig {
        val f = checkoutFixture(tmp.root, TOTAL_A)
        coEvery { f.engine.getOrder(TABLE_B) } returns checkoutOrder(TOTAL_B, id = TABLE_B, table = 6)
        coEvery { f.engine.listCartLines(TABLE_B) } returns listOf(cartLine(2))
        coEvery { f.engine.leaveOrder(any(), any()) } returns SlipOutcome.NOTHING_TO_PRINT
        coEvery { f.engine.checkout(any(), any(), any()) } returns sale()
        val r = startCheckout(f, context)
        r.model.selectSplit(2)
        r.model.selectMethod(PaymentMethod.CARD)
        r.model.validate()
        runCurrent()
        assertEquals(SHARE, r.state.taken.single().cents)
        r.order.leave(LeaveReason.NAVIGATE)
        return r
    }

    private fun TestScope.opened(
        r: CheckoutRig,
        orderId: Long,
    ): CheckoutViewModel = CheckoutViewModel(r.entry, orderId, uptime = unhurried()).also { runCurrent() }

    @Test
    fun payingAnotherTableKeepsTheShareAlreadyPaid() =
        runTest {
            val r = shareTakenAtTableA()

            val b = opened(r, TABLE_B)
            assertTrue("the share of table A is not the other table's", b.state.value.taken.isEmpty())
            b.validate()
            runCurrent()
            assertEquals(CheckoutStep.DONE, b.state.value.step)

            val again = opened(r, ORDER_ID)
            assertEquals(SHARE, again.state.value.taken.single().cents)
            assertEquals(PaymentMethod.CARD, again.state.value.taken.single().method)
            assertEquals(TOTAL_A - SHARE, again.state.value.amounts.restCents)
        }

    @Test
    fun aShareTakenAtAnotherTableKeepsBoth() =
        runTest {
            val r = shareTakenAtTableA()
            val b = opened(r, TABLE_B)
            b.selectSplit(2)
            b.selectMethod(PaymentMethod.CARD)
            b.validate()
            runCurrent()

            assertEquals(SHARE, opened(r, ORDER_ID).state.value.taken.single().cents)
            assertEquals(TOTAL_B / 2, opened(r, TABLE_B).state.value.taken.single().cents)
        }

    @Test
    fun aLockKeepsTheShare() =
        runTest {
            val r = shareTakenAtTableA()

            r.order.resetLocal()

            assertEquals(SHARE, opened(r, ORDER_ID).state.value.taken.single().cents)
        }

    @Test
    fun theLastShareSignsEachShareOnceAndForgetsThem() =
        runTest {
            val r = shareTakenAtTableA()
            opened(r, TABLE_B).validate()
            runCurrent()

            val again = opened(r, ORDER_ID)
            again.selectMethod(PaymentMethod.CARD)
            again.validate()
            runCurrent()

            val sent = slot<List<PaymentPart>>()
            coVerify(exactly = 1) { r.f.engine.checkout(ORDER_ID, capture(sent), any()) }
            assertEquals(listOf(SHARE, SHARE), sent.captured.map { it.amountCents })
            assertTrue(r.order.heldPartsFor(ORDER_ID).isEmpty())
        }

    /** The screen went away while the engine signed: nothing is left to charge again. */
    @Test
    fun aSaleSignedWithoutItsScreenForgetsTheShares() =
        runTest {
            val r = shareTakenAtTableA()
            val answer = CompletableDeferred<Unit>()
            coEvery { r.f.engine.checkout(ORDER_ID, any(), any()) } coAnswers {
                answer.await()
                sale()
            }
            r.order.loadOrder(ORDER_ID)
            r.sales.start(SaleRequest(ORDER_ID, false, emptyList(), null, TOTAL_A, 0L))
            r.order.leave(LeaveReason.NAVIGATE)
            runCurrent()
            assertEquals(1, r.order.heldPartsFor(ORDER_ID).size)

            answer.complete(Unit)
            runCurrent()

            assertTrue(r.order.heldPartsFor(ORDER_ID).isEmpty())
        }

    /** A checkout opened while the sale is signed shows the shares again when the engine refuses the sale. */
    @Test
    fun aRefusedSaleShowsTheSharesToTheNextScreen() =
        runTest {
            val r = shareTakenAtTableA()
            val answer = CompletableDeferred<Unit>()
            coEvery { r.f.engine.checkout(ORDER_ID, any(), any()) } coAnswers {
                answer.await()
                sale(success = false, error = "fdm_unavailable")
            }
            r.sales.start(SaleRequest(ORDER_ID, false, emptyList(), null, TOTAL_A, 0L))
            r.order.resetLocal()
            val next = opened(r, ORDER_ID)
            assertEquals(CheckoutStep.PROCESSING, next.state.value.step)

            answer.complete(Unit)
            runCurrent()

            assertEquals(CheckoutStep.PAY, next.state.value.step)
            assertEquals(SHARE, next.state.value.taken.single().cents)
        }

    private companion object {
        const val TABLE_B = 8L
        const val TOTAL_A = 6_000L
        const val TOTAL_B = 2_000L
        const val SHARE = 3_000L
    }
}
