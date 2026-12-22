package dev.nuagemagique.pilipos.feature.order

import android.content.Context
import androidx.compose.foundation.layout.Box
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import dev.nuagemagique.pilipos.ui.components.NumPadKey
import dev.nuagemagique.pilipos.ui.feedback.ToastVariant
import dev.nuagemagique.pilipos.ui.format.LineAmount
import dev.nuagemagique.pilipos.ui.text.ProvideUiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import io.mockk.coEvery
import io.mockk.coVerify
import io.mockk.coVerifyOrder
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
import org.robolectric.annotation.Config
import uniffi.pos_ffi.CartLine
import uniffi.pos_ffi.CheckoutResult
import uniffi.pos_ffi.LeaveReason
import uniffi.pos_ffi.PosException
import uniffi.pos_ffi.SlipOutcome
import uniffi.pos_ffi.TakeawayTag

private fun tag(
    payOnCollection: Boolean = false,
    time: String? = null,
) = TakeawayTag(
    orderId = ORDER_ID,
    day = "2026-12-22",
    number = 61,
    label = "E-61",
    customerName = null,
    customerPhone = null,
    payOnCollection = payOnCollection,
    pickupTime = time,
)

/** The pickup time typed on the pad, as plain rules (`utils/takeaway.ts`). */
class PickupTimeTest {
    @Test
    fun fourDigitsMakeAnHour() {
        val typed = "19305".fold("") { digits, d -> PickupTime.press(digits, NumPadKey.Digit(d)) }
        assertEquals("1930", typed)
        assertEquals("19:30", PickupTime.value(typed))
        assertEquals("193", PickupTime.press(typed, NumPadKey.Backspace))
        assertEquals("", PickupTime.press(typed, NumPadKey.Clear))
    }

    @Test
    fun whatIsLeftToTypeIsShown() {
        assertEquals("__:__", PickupTime.display(""))
        assertEquals("19:3_", PickupTime.display("193"))
    }

    @Test
    fun anythingElseIsNotATime() {
        listOf("", "19", "2400", "1960").forEach { assertNull(it, PickupTime.value(it)) }
        assertEquals("00:05", PickupTime.value("0005"))
    }
}

/** The dialog and the cart of a takeaway paid on collection (`PickupDialog.vue`, `CartSidebar.vue`). */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
class TakeawayPickupContentTest {
    @get:Rule
    val compose = createComposeRule()

    private val catalog = I18nTestSupport.catalog()
    private val seen = mutableListOf<String?>()
    private val actions =
        OrderCartActions(onPickup = { seen += "pickup" }, onCloseCancelled = { seen += "close" }, onSend = { seen += "send" })

    private val takeaway =
        OrderCartState(
            order = order(table = null, totalCents = 650),
            rows = listOf(CartRow(cartLine(1, 10, "Maki saumon", unsent = 1), LineAmount.Total(650))),
            canPay = true,
            unsentCount = 1,
        )

    private fun cart(state: OrderCartState) {
        compose.setContent {
            PiliTheme { ProvideUiText(AppLanguage.FR, catalog) { Box { OrderCartColumn(state, actions) } } }
        }
        compose.waitForIdle()
    }

    @Test
    fun withoutTheOptionATakeawayIsPaidAtOnce() {
        cart(takeaway)
        compose.onNodeWithTag("cart_pay").assertIsEnabled()
        compose.onNodeWithTag("cart_pickup").assertDoesNotExist()
        compose.onNodeWithTag("cart_send_primary").assertDoesNotExist()
    }

    @Test
    fun withTheOptionTheButtonIsAbovePay() {
        cart(takeaway.copy(pickup = PickupView(canSet = true)))
        compose.onNodeWithTag("cart_pay").assertIsEnabled()
        compose.onNodeWithTag("cart_pickup").performClick()
        assertEquals(listOf<String?>("pickup"), seen)
    }

    @Test
    fun paidOnCollectionItIsSentLikeATableWithoutAProvisionalBill() {
        cart(takeaway.copy(pickup = PickupView(payOnCollection = true, time = "19:30")))
        compose.onNodeWithTag("cart_send_primary").assertIsEnabled()
        compose.onNodeWithTag("cart_pay_secondary").assertIsEnabled()
        compose.onNodeWithTag("cart_prebill").assertDoesNotExist()
        compose.onNodeWithTag("cart_pickup").assertDoesNotExist()
        compose.onNodeWithTag("cart_pickup_time").assertTextEquals("Retrait 19:30")
    }

    @Test
    fun anEmptiedOneIsClosed() {
        cart(takeaway.copy(rows = emptyList(), unsentCount = 0, pickup = PickupView(payOnCollection = true)))
        compose.onNodeWithTag("cart_pay").assertDoesNotExist()
        compose.onNodeWithTag("cart_pickup_time").assertTextEquals("Heure du retrait")
        compose.onNodeWithTag("cart_close_cancelled").performClick()
        assertEquals(listOf<String?>("close"), seen)
    }

    @Test
    fun theDialogTakesAnHourOrNone() {
        compose.setContent {
            PiliTheme {
                ProvideUiText(AppLanguage.FR, catalog) { Box { PickupDialog(null, onConfirm = { seen += it }, onCancel = {}) } }
            }
        }
        "2460".forEach { compose.onNodeWithTag("numpad_key_$it").performClick() }
        compose.onNodeWithTag("pickup_confirm").assertIsNotEnabled()
        compose.onNodeWithTag("numpad_clear").performClick()
        "1930".forEach { compose.onNodeWithTag("numpad_key_$it").performClick() }
        compose.onNodeWithTag("pickup_time").assertTextEquals("19:30")
        compose.onNodeWithTag("pickup_confirm").performClick()
        compose.onNodeWithTag("pickup_no_time").performClick()
        assertEquals(listOf("19:30", null), seen)
    }
}

/** What the order model asks the engine for a takeaway paid on collection. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class TakeawayPickupFlowTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private suspend fun TestScope.ready(
        enabled: Boolean = true,
        cart: List<CartLine> = listOf(cartLine(1, 10, "Maki saumon", unsent = 1)),
        tag: TakeawayTag = tag(),
    ): OrderRig {
        val world = OrderWorld(cart = cart)
        val f = orderFixture(tmp.root, world)
        coEvery { f.engine.getSettings() } returns posSettings().copy(takeawayPayOnCollection = enabled)
        coEvery { f.engine.getOrder(any()) } returns order(table = null, totalCents = 650)
        coEvery { f.engine.getTakeawayTag(any()) } returns tag
        coEvery { f.engine.leaveOrder(any(), any()) } returns SlipOutcome.PRINTED
        val r = startOrder(f, world, context)
        r.login()
        runCurrent()
        return r
    }

    private fun sale(error: String? = null) =
        CheckoutResult(
            success = error == null,
            ticket = null,
            error = error,
            fdmConnected = true,
            fiscalEventId = null,
            delivery = null,
            kitchenSlip = null,
        )

    @Test
    fun offByDefaultNothingIsOffered() =
        runTest {
            val r = ready(enabled = false)
            assertFalse(r.state.cart.pickup.canSet)
            r.model.askPickup()
            runCurrent()
            assertEquals(OrderDialog.None, r.state.dialog)
        }

    @Test
    fun theTimeIsStoredThenTheOrderGoesToTheKitchen() =
        runTest {
            val r = ready()
            coEvery { r.f.engine.setTakeawayPickup(any(), any(), any()) } returns tag(true, "19:30")
            assertTrue(r.state.cart.pickup.canSet)
            r.model.askPickup()
            runCurrent()
            assertEquals(OrderDialog.Pickup(null), r.state.dialog)
            r.model.savePickup("19:30")
            runCurrent()

            coVerifyOrder {
                r.f.engine.setTakeawayPickup(ORDER_ID, true, "19:30")
                r.f.engine.leaveOrder(ORDER_ID, LeaveReason.SEND_TO_KITCHEN)
            }
            assertEquals(OrderDialog.None, r.state.dialog)
            assertEquals("19:30", r.state.cart.pickup.time)
            assertTrue(r.state.cart.kitchenFirst)
        }

    @Test
    fun aNewTimeIsStoredWithoutSendingAgain() =
        runTest {
            val r = ready(tag = tag(true, "19:30"))
            coEvery { r.f.engine.setTakeawayPickup(any(), any(), any()) } returns tag(true, "20:00")
            r.model.askPickup()
            runCurrent()
            assertEquals(OrderDialog.Pickup("19:30"), r.state.dialog)
            r.model.savePickup("20:00")
            runCurrent()
            assertEquals("20:00", r.state.cart.pickup.time)
            coVerify(exactly = 0) { r.f.engine.leaveOrder(any(), any()) }
        }

    @Test
    fun aRefusalSendsNothing() =
        runTest {
            val r = ready()
            coEvery { r.f.engine.setTakeawayPickup(any(), any(), any()) } throws
                PosException.Coded("takeaway_pickup_disabled", emptyMap())
            r.model.savePickup(null)
            runCurrent()
            assertEquals(ToastVariant.Error, r.lastToast().variant)
            coVerify(exactly = 0) { r.f.engine.leaveOrder(any(), any()) }
        }

    @Test
    fun aCancelledOrderIsClosedWithNothingToPay() =
        runTest {
            val r = ready(cart = emptyList(), tag = tag(true))
            coEvery { r.f.engine.checkout(any(), any(), any()) } returns sale()
            var left = 0
            r.model.closeCancelledPickup { left++ }
            runCurrent()
            coVerifyOrder {
                r.f.engine.leaveOrder(ORDER_ID, LeaveReason.SEND_TO_KITCHEN)
                r.f.engine.checkout(ORDER_ID, emptyList(), null)
            }
            assertEquals(1, left)
            assertNull(r.order.current.value)
        }

    @Test
    fun aRefusedCloseKeepsTheOrder() =
        runTest {
            val r = ready(cart = emptyList(), tag = tag(true))
            coEvery { r.f.engine.checkout(any(), any(), any()) } returns sale("order_no_lines")
            var left = 0
            r.model.closeCancelledPickup { left++ }
            runCurrent()
            assertEquals(0, left)
            assertEquals(ToastVariant.Error, r.lastToast().variant)
            assertFalse(r.state.cart.pickup.closing)
            assertEquals(ORDER_ID, r.order.current.value?.id)
        }
}
