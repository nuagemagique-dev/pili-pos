package dev.nuagemagique.pilipos.feature.checkout

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.engine.EngineFixture
import dev.nuagemagique.pilipos.ui.state.ServiceAct
import io.mockk.coEvery
import io.mockk.coVerify
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import uniffi.pos_ffi.BillSplit
import uniffi.pos_ffi.BillUnits
import uniffi.pos_ffi.PosException
import uniffi.pos_ffi.SlipOutcome

/** The separate bill of one person: made from the dishes checked, paid on its own, then back to the table. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class CheckoutBillViewModelTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()
    private val billId = 8L
    private val lines =
        listOf(
            cartLine(1, name = "Burger", quantity = 2, unitPriceCents = 2_800L),
            cartLine(2, name = "Dame Blanche", quantity = 1, unitPriceCents = 900L),
        )
    private val split = BillSplit(checkoutOrder(2_800L, id = billId), ORDER_ID, 3_700L, SlipOutcome.NOTHING_TO_PRINT)
    private val locked = PosException.Coded("bill_split_open", emptyMap())

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private fun TestScope.tableFixture(): EngineFixture {
        val f = checkoutFixture(tmp.root, 6_500L, lines)
        coEvery { f.engine.startBillSplit(ORDER_ID, any()) } returns split
        coEvery { f.engine.cancelBillSplit(billId) } returns checkoutOrder(6_500L)
        coEvery { f.engine.getOrder(billId) } returns split.order
        coEvery { f.engine.listCartLines(billId) } returns listOf(cartLine(9, name = "Burger", unitPriceCents = 2_800L))
        return f
    }

    private suspend fun TestScope.billCheckout(f: EngineFixture): CheckoutRig {
        coEvery { f.engine.getOpenBillSplit(billId) } returns split
        return startCheckout(f, context, orderId = billId)
    }

    @Test
    fun theDishesCheckedBecomeABillWithItsOwnCheckout() =
        runTest {
            val f = tableFixture()
            val r = startCheckout(f, context)
            r.model.selectDishes()
            runCurrent()
            assertFalse(r.state.separateAllowed)
            r.model.stepDish(1, 1)
            runCurrent()
            assertTrue(r.state.separateAllowed)

            r.model.startSeparateBill()
            r.model.startSeparateBill()
            runCurrent()

            coVerify(exactly = 1) { f.engine.startBillSplit(ORDER_ID, listOf(BillUnits(1, 1))) }
            coVerify(exactly = 0) { f.engine.checkout(any(), any(), any()) }
            assertEquals(listOf(CheckoutEffect.OpenBill(billId)), r.effects)
            assertFalse(r.state.canValidate)
        }

    @Test
    fun aRefusalStaysOnTheTableWithItsText() =
        runTest {
            val f = tableFixture()
            coEvery { f.engine.startBillSplit(ORDER_ID, any()) } throws locked
            val r = startCheckout(f, context)
            r.model.selectDishes()
            r.model.toggleDish(2)
            runCurrent()

            r.model.startSeparateBill()
            runCurrent()

            assertTrue(r.effects.isEmpty())
            assertNotNull(r.state.error)
            assertTrue(r.state.separateAllowed)
        }

    @Test
    fun everyDishCheckedIsTheOrdinaryCheckoutAndTheBowlOptionsFollowTheirBowl() {
        val option = cartLine(3, name = "Bouillon").copy(bowlLineId = 2L)
        val state =
            CheckoutUiState(
                hasOrder = true,
                canTakePayment = true,
                orderType = uniffi.pos_ffi.OrderType.DINE_IN,
                tableNumber = 5,
                splitMode = SplitMode.DISHES,
                summary = CheckoutSummary(lines = lines + option),
            )
        assertFalse(state.copy(pick = mapOf(1L to 2, 2L to 1)).separateAllowed)
        assertFalse(state.copy(pick = mapOf(3L to 1)).separateAllowed)
        val bowl = state.copy(pick = mapOf(2L to 1, 3L to 1))
        assertTrue(bowl.separateAllowed)
        assertEquals(listOf(2L), bowl.separateUnits.map { it.lineId })
        assertFalse(bowl.copy(tableNumber = null, orderType = uniffi.pos_ffi.OrderType.TAKEAWAY).separateAllowed)
        assertFalse(bowl.copy(canTakePayment = false).separateAllowed)
        assertFalse(bowl.copy(bill = SeparateBill(1L, 0L)).separateAllowed)
    }

    @Test
    fun aPaidBillGoesBackToTheTableForTheNextPerson() =
        runTest {
            val f = tableFixture()
            coEvery { f.engine.checkout(billId, any(), any()) } returns sale()
            val r = billCheckout(f)
            assertEquals(SeparateBill(ORDER_ID, 3_700L), r.state.bill)
            val acts = actsOf(r)

            r.model.validate()
            runCurrent()
            assertEquals(CheckoutStep.DONE, r.state.step)
            advanceTimeBy(DONE_AUTO_RETURN_MS + 1)
            runCurrent()

            coVerify(exactly = 1) { f.engine.checkout(billId, any(), any()) }
            assertEquals(listOf(ServiceAct.PAID_SEPARATELY), acts)
            assertEquals(listOf(CheckoutEffect.NextBill(ORDER_ID)), r.effects)
        }

    @Test
    fun backGivesTheBillUp() =
        runTest {
            val f = tableFixture()
            val r = billCheckout(f)

            r.model.back()
            runCurrent()

            coVerify(exactly = 1) { f.engine.cancelBillSplit(billId) }
            assertEquals(listOf(CheckoutEffect.NextBill(ORDER_ID)), r.effects)
        }

    @Test
    fun aBillWithAChargedCardCannotBeGivenUp() =
        runTest {
            val f = tableFixture()
            coEvery { f.engine.cancelBillSplit(billId) } throws locked
            val r = billCheckout(f)

            r.model.back()
            runCurrent()

            assertTrue(r.effects.isEmpty())
            assertNotNull(r.state.error)
            assertFalse(r.state.billBusy)
        }

    @Test
    fun aTableWithABillStillToPayOpensThatBill() =
        runTest {
            val f = tableFixture()
            coEvery { f.engine.getOpenBillSplit(ORDER_ID) } returns split
            val r = startCheckout(f, context)

            assertNull(r.state.bill)
            assertEquals(listOf(CheckoutEffect.OpenBill(billId)), r.effects)
        }

    @Test
    fun theNextPersonStartsByDishesUnlessOneDishIsLeft() =
        runTest {
            val f = tableFixture()
            assertTrue(startCheckout(f, context, startOnDishes = true).state.dishMode)
        }

    @Test
    fun theLastDishIsPaidAtOnce() =
        runTest {
            val f = checkoutFixture(tmp.root, 900L, listOf(lines[1]))
            assertFalse(startCheckout(f, context, startOnDishes = true).state.dishMode)
        }
}
