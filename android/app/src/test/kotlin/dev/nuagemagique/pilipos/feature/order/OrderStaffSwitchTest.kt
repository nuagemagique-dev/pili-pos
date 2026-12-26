package dev.nuagemagique.pilipos.feature.order

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.ui.feedback.ToastVariant
import dev.nuagemagique.pilipos.ui.input.unhurried
import io.mockk.coEvery
import io.mockk.coVerify
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import uniffi.pos_ffi.CheckoutResult
import uniffi.pos_ffi.DiscountInput
import uniffi.pos_ffi.DiscountKind
import uniffi.pos_ffi.DiscountReason
import uniffi.pos_ffi.DiscountResult
import uniffi.pos_ffi.DiscountTarget
import uniffi.pos_ffi.PosException
import uniffi.pos_ffi.SlipOutcome
import uniffi.pos_ffi.StaffSwitch

/** The manager's actions on an order while one tap switches staff: no PIN, unless the engine still wants it. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class OrderStaffSwitchTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()
    private val tenPercent = DiscountInput(DiscountTarget.Order, DiscountKind.PERCENT, 10L, DiscountReason.COMMERCIAL_GESTURE, null)

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private suspend fun TestScope.start(
        enabled: Boolean = true,
        uptime: () -> Long = unhurried(),
    ): OrderRig {
        val world = OrderWorld(cart = listOf(cartLine(1, 10, "Maki saumon", quantity = 2)))
        val f = orderFixture(tmp.root, world)
        coEvery { f.engine.getStaffSwitch() } returns StaffSwitch(enabled, if (enabled) listOf(ADMIN_INSZ) else emptyList())
        val r = startOrder(f, world, context, uptime = uptime)
        r.login()
        runCurrent()
        return r
    }

    private fun checkout(
        success: Boolean,
        error: String? = null,
    ) = CheckoutResult(
        success = success,
        ticket = null,
        error = error,
        fdmConnected = true,
        fiscalEventId = null,
        delivery = null,
        kitchenSlip = null,
    )

    private fun discounted() = DiscountResult(order(), SlipOutcome.NOTHING_TO_PRINT, null, false, null)

    // ── Customer left without paying ──────────────────────────────

    @Test
    fun closingUnpaidAsksForAConfirmationInsteadOfThePin() =
        runTest {
            val r = start()

            r.model.askCloseUnpaid()

            assertEquals(OrderDialog.CloseUnpaid("Alice", askPin = false), r.state.dialog)
            coVerify(exactly = 0) { r.f.engine.closeUnpaid(any(), any(), any()) }
        }

    @Test
    fun withTheOptionOffClosingUnpaidAsksForThePin() =
        runTest {
            val r = start(enabled = false)

            r.model.askCloseUnpaid()

            assertEquals(OrderDialog.CloseUnpaid("Alice", askPin = true), r.state.dialog)
        }

    @Test
    fun aDoubleTapOnTheMenuRowDoesNotConfirmTheUnpaidSale() =
        runTest {
            var now = 5_000L
            val r = start(uptime = { now })
            coEvery { r.f.engine.closeUnpaid(ORDER_ID, ADMIN_INSZ, null) } returns checkout(true)
            r.model.askCloseUnpaid()

            now += 300
            assertFalse(r.model.confirmUnpaid())
            coVerify(exactly = 0) { r.f.engine.closeUnpaid(any(), any(), any()) }

            now += 700
            assertTrue(r.model.confirmUnpaid())
        }

    @Test
    fun theConfirmationClosesTheSaleWithoutAPin() =
        runTest {
            val r = start()
            coEvery { r.f.engine.closeUnpaid(ORDER_ID, ADMIN_INSZ, null) } returns checkout(true)
            r.model.askCloseUnpaid()

            assertTrue(r.model.confirmUnpaid())
            runCurrent()

            coVerify(exactly = 1) { r.f.engine.closeUnpaid(ORDER_ID, ADMIN_INSZ, null) }
            assertNull(r.state.order)
        }

    @Test
    fun whenTheEngineStillWantsThePinTheUnpaidPadOpens() =
        runTest {
            val r = start()
            coEvery { r.f.engine.closeUnpaid(any(), any(), null) } returns checkout(false, "pin_required")
            r.model.askCloseUnpaid()

            assertFalse(r.model.confirmUnpaid())

            assertEquals(OrderDialog.CloseUnpaid("Alice", askPin = true), r.state.dialog)
            assertEquals(ORDER_ID, r.state.order?.id)
            assertTrue(r.toasts.toasts.value.isEmpty())
        }

    @Test
    fun aPinRequiredThrownByTheEngineOpensTheUnpaidPadToo() =
        runTest {
            val r = start()
            coEvery { r.f.engine.closeUnpaid(any(), any(), null) } throws PosException.Coded("pin_required", emptyMap())
            r.model.askCloseUnpaid()

            assertFalse(r.model.confirmUnpaid())

            assertEquals(OrderDialog.CloseUnpaid("Alice", askPin = true), r.state.dialog)
        }

    @Test
    fun anyOtherRefusalOfTheUnpaidSaleIsAToastAndTheOrderStays() =
        runTest {
            val r = start()
            coEvery { r.f.engine.closeUnpaid(any(), any(), null) } returns checkout(false, "fdm_unreachable")
            r.model.askCloseUnpaid()

            assertFalse(r.model.confirmUnpaid())

            assertEquals(OrderDialog.None, r.state.dialog)
            assertEquals(ToastVariant.Error, r.lastToast().variant)
            assertEquals(ORDER_ID, r.state.order?.id)
        }

    // ── Discount ──────────────────────────────────────────────────

    @Test
    fun aDiscountIsAppliedWithoutThePad() =
        runTest {
            val r = start()
            coEvery { r.f.engine.applyDiscount(ORDER_ID, tenPercent, ADMIN_INSZ, null) } returns discounted()
            r.model.askDiscount()

            r.model.chooseDiscount(tenPercent)
            runCurrent()

            coVerify(exactly = 1) { r.f.engine.applyDiscount(ORDER_ID, tenPercent, ADMIN_INSZ, null) }
            assertEquals(OrderDialog.None, r.state.dialog)
            assertEquals(ToastVariant.Success, r.lastToast().variant)
        }

    @Test
    fun whenTheEngineStillWantsThePinTheDiscountPadOpens() =
        runTest {
            val r = start()
            coEvery { r.f.engine.applyDiscount(any(), any(), any(), null) } throws PosException.Coded("pin_required", emptyMap())
            r.model.askDiscount()

            r.model.chooseDiscount(tenPercent)
            runCurrent()

            assertEquals(OrderDialog.DiscountPin("Alice", DiscountAction.Apply(tenPercent)), r.state.dialog)
        }

    @Test
    fun withTheOptionOffTheDiscountAsksForThePin() =
        runTest {
            val r = start(enabled = false)
            r.model.askDiscount()

            r.model.chooseDiscount(tenPercent)
            runCurrent()

            assertEquals(OrderDialog.DiscountPin("Alice", DiscountAction.Apply(tenPercent)), r.state.dialog)
            coVerify(exactly = 0) { r.f.engine.applyDiscount(any(), any(), any(), any()) }
        }
}
