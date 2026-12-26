package dev.nuagemagique.pilipos.ui.feedback

import androidx.compose.ui.test.junit4.v2.createComposeRule
import dev.nuagemagique.pilipos.feature.webshop.webshopOrder
import dev.nuagemagique.pilipos.ui.state.SessionStore
import dev.nuagemagique.pilipos.ui.state.WebshopOrdersStore
import io.mockk.every
import io.mockk.mockk
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asFlow
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import uniffi.pos_ffi.User
import uniffi.pos_ffi.WebshopOrderSummary
import java.time.Instant

@RunWith(RobolectricTestRunner::class)
class OrderChimeOverlayTest {
    @get:Rule
    val compose = createComposeRule()

    private class FakePlayer : OrderChimePlayer {
        var plays = 0

        override fun play() {
            plays += 1
        }
    }

    private val player = FakePlayer()
    private val loaded = MutableStateFlow(true)
    private val orders = MutableStateFlow<List<WebshopOrderSummary>>(emptyList())
    private val user = MutableStateFlow<User?>(null)
    private val start = Instant.parse("2026-10-09T10:00:00Z")

    private fun show() {
        // The clock of the chime never stops by itself: the test moves it.
        compose.mainClock.autoAdvance = false
        val store =
            mockk<WebshopOrdersStore> {
                every { loaded } returns this@OrderChimeOverlayTest.loaded
                every { orders } returns this@OrderChimeOverlayTest.orders
            }
        val session = mockk<SessionStore> { every { currentUser } returns this@OrderChimeOverlayTest.user }
        val overlay = OrderChimeOverlay(store, player, session)
        overlay.now = { start.plusMillis(compose.mainClock.currentTime) }
        compose.setContent { overlay.Content() }
        settle()
    }

    private fun settle() = compose.mainClock.advanceTimeBy(1L)

    private fun order(
        id: Long,
        waitedMinutes: Long = 0,
        fiscal: String = "pending",
    ) = webshopOrder(
        id,
        hubrise = if (fiscal == "pending") "new" else "cancelled",
        fiscal = fiscal,
        createdAt = start.minusSeconds(waitedMinutes * 60).toString(),
    )

    private fun list(vararg listed: WebshopOrderSummary) {
        orders.value = listed.toList()
        settle()
    }

    @Test
    fun theOverlayIsBelowEveryVisibleOne() {
        assertEquals(10, OrderChimeOverlay(mockk(), player, mockk()).order)
    }

    @Test
    fun aNewOrderRingsAtOnceThenEveryTenSecondsUntilItIsAnswered() {
        user.value = mockk(relaxed = true)
        show()
        assertEquals(0, player.plays)

        list(order(1))
        assertEquals(1, player.plays)
        compose.mainClock.advanceTimeBy(WAITING_CHIME_EVERY_MS + LATE_TICK_MS)
        assertEquals(2, player.plays)

        list()
        compose.mainClock.advanceTimeBy(3 * WAITING_CHIME_EVERY_MS)
        assertEquals(2, player.plays)
    }

    @Test
    fun anOrderAlreadyWaitingWhenTheBoardLoadsRingsToo() {
        loaded.value = false
        user.value = mockk(relaxed = true)
        orders.value = listOf(order(1, waitedMinutes = 20))
        show()
        assertEquals(0, player.plays)

        loaded.value = true
        settle()
        assertEquals(1, player.plays)
    }

    @Test
    fun withNobodyLoggedInOnlyARecentOrderRings() {
        orders.value = listOf(order(1, waitedMinutes = 10))
        show()
        compose.mainClock.advanceTimeBy(3 * WAITING_CHIME_EVERY_MS)
        assertEquals(0, player.plays)

        list(order(1, waitedMinutes = 10), order(2))
        assertEquals(1, player.plays)
    }

    @Test
    fun anOrderCancelledAfterItsSignatureRingsOnce() {
        user.value = mockk(relaxed = true)
        show()

        list(order(1, fiscal = "refund_pending"))
        assertEquals(1, player.plays)
        compose.mainClock.advanceTimeBy(5 * WAITING_CHIME_EVERY_MS)
        assertEquals(1, player.plays)
        list(order(1, fiscal = "refund_pending"), order(2, fiscal = "cancel_pending"))
        assertEquals(2, player.plays)
    }

    @Test
    fun playOnIncreaseSkipsTheFirstValueAndEverythingThatDoesNotRise() =
        runTest {
            val fake = FakePlayer()

            playOnIncrease(listOf(2, 3, 3, 1, 1, 4).asFlow(), fake)

            assertEquals(2, fake.plays)
        }
}
