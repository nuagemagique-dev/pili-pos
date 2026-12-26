package dev.nuagemagique.pilipos.feature.webshop

import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeUp
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import dev.nuagemagique.pilipos.ui.text.ProvideUiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.pos_ffi.WebshopOrderSummary

/** An order that lands above what a column shows (seen on the till, 2026-12-25) is on screen or announced. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
class WebshopScrollTest {
    @get:Rule
    val compose = createComposeRule()

    private val catalog = I18nTestSupport.catalog()
    private var state by mutableStateOf(WebshopUiState(signedIn = true, isManager = true, hubriseVisible = true, now = NOW))

    private fun show(
        orders: List<WebshopOrderSummary>,
        language: AppLanguage = AppLanguage.FR,
    ) {
        state = state.copy(orders = orders)
        compose.setContent {
            PiliTheme { ProvideUiText(language, catalog) { Box { WebshopContent(state, WebshopCallbacks()) } } }
        }
        compose.waitForIdle()
    }

    private fun nowLists(orders: List<WebshopOrderSummary>) {
        state = state.copy(orders = orders)
        compose.waitForIdle()
    }

    /** An order in the kitchen for 12:[minute]. */
    private fun kitchen(
        id: Long,
        minute: Int,
    ) = webshopOrder(id, hubrise = "accepted", fiscal = "signed_n", confirmed = "2026-10-09T10:$minute:00Z", items = List(3) { item() })

    private fun ready(
        id: Long,
        minute: Int,
    ) = kitchen(id, minute).copy(hubriseStatus = "awaiting_collection")

    private fun new(
        id: Long,
        minute: Int,
    ) = webshopOrder(id, createdAt = "2026-10-09T10:$minute:00Z", items = List(3) { item() })

    private val four = listOf(kitchen(1, 40), kitchen(2, 42), kitchen(3, 44), kitchen(4, 46))

    private fun scroll(column: String) {
        compose.onNodeWithTag("webshop_col_$column").performTouchInput { swipeUp(startY = 700f, endY = 100f) }
        compose.waitForIdle()
    }

    private fun top(id: Long) = compose.onNodeWithTag("webshop_card_$id").getUnclippedBoundsInRoot().top.value

    @Test
    fun atTheTopOfTheKitchenAMoreUrgentOrderIsShownFirst() {
        show(four)

        nowLists(four + kitchen(9, 31))

        compose.onNodeWithTag("webshop_card_9").assertIsDisplayed()
        assertTrue(top(9) < top(1))
        compose.onNodeWithTag("webshop_col_kitchen_above").assertDoesNotExist()
    }

    @Test
    fun scrolledDownAMoreUrgentOrderIsAnnouncedAndTheListStays() {
        show(four)
        scroll("kitchen")
        val before = top(3)
        compose.onNodeWithTag("webshop_col_kitchen_above").assertDoesNotExist()

        nowLists(four + kitchen(9, 31))

        assertEquals("the list does not move under the finger", before, top(3), 0.5f)
        compose.onNodeWithTag("webshop_col_kitchen_above").assertIsDisplayed()
        compose.onNodeWithTag("webshop_col_kitchen_above").assertTextContains("1 commande plus urgente au-dessus")

        nowLists(four + kitchen(9, 31) + kitchen(10, 32))
        compose.onNodeWithTag("webshop_col_kitchen_above").assertTextContains("2 commandes plus urgentes au-dessus")

        compose.onNodeWithTag("webshop_col_kitchen_above").performClick()
        compose.waitForIdle()
        compose.onNodeWithTag("webshop_card_9").assertIsDisplayed()
        compose.onNodeWithTag("webshop_col_kitchen_above").assertDoesNotExist()
    }

    @Test
    fun theReadyColumnAnnouncesItToo() {
        show(four.map { it.copy(hubriseStatus = "awaiting_collection") })
        scroll("ready")

        nowLists(state.orders + ready(9, 31))

        compose.onNodeWithTag("webshop_col_ready_above").assertIsDisplayed()
    }

    @Test
    fun theNewColumnAnnouncesAnOrderThatComesBackToItsTop() {
        val orders = listOf(new(1, 20), new(2, 21), new(3, 22), new(4, 23))
        show(orders)
        scroll("new")

        // Signed long ago and cancelled by the platform now: the oldest, so on top.
        nowLists(orders + new(9, 10).copy(hubriseStatus = "cancelled", webshop = webshopState(9, "refund_pending")))

        compose.onNodeWithTag("webshop_col_new_above").assertIsDisplayed()
    }

    @Test
    fun atTheTopTheNewColumnShowsItAtOnce() {
        val orders = listOf(new(1, 20), new(2, 21), new(3, 22))
        show(orders)

        nowLists(orders + new(9, 10))

        compose.onNodeWithTag("webshop_card_9").assertIsDisplayed()
    }

    @Test
    fun anOrderThatArrivesBelowIsNotAnnounced() {
        show(four)
        scroll("kitchen")

        nowLists(four + kitchen(9, 58))

        compose.onNodeWithTag("webshop_col_kitchen_above").assertDoesNotExist()
    }

    @Test
    fun theFinishedColumnStaysAtItsTopAndAnnouncesNothing() {
        val done = List(5) { webshopOrder(it + 1L, hubrise = "completed", fiscal = "signed_n", createdAt = "2026-10-09T09:1$it:00Z") }
        state = state.copy(showDone = true)
        show(done)
        val last = webshopOrder(9, hubrise = "completed", fiscal = "signed_n", createdAt = "2026-10-09T10:20:00Z")

        nowLists(done + last)
        compose.onNodeWithTag("webshop_card_9").assertIsDisplayed()

        scroll("done")
        nowLists(done + last + last.copy(id = 10, createdAt = "2026-10-09T10:21:00Z"))
        compose.onNodeWithTag("webshop_col_done_above").assertDoesNotExist()
    }

    /** Seen on the till, 2026-12-26: on a card at the bottom of the window the two tickets opened below it. */
    @Test
    fun theReprintChoicesOfTheLowestCardAreOnScreenAndMoveNothing() {
        state = state.copy(orders = four)
        val callbacks = WebshopCallbacks(onReprint = { state = state.copy(dialog = WebshopDialog.Reprint(it.id)) })
        compose.setContent {
            PiliTheme {
                ProvideUiText(AppLanguage.FR, catalog) {
                    Box {
                        WebshopContent(state, callbacks)
                        WebshopDialogs(state, callbacks)
                    }
                }
            }
        }
        compose.waitForIdle()
        compose.onNodeWithTag("webshop_card_3_reprint").performScrollTo().assertIsDisplayed()
        val before = top(3)

        compose.onNodeWithTag("webshop_card_3_reprint").performClick()
        compose.waitForIdle()

        compose.onNodeWithTag("webshop_reprint_kitchen").assertIsDisplayed()
        compose.onNodeWithTag("webshop_reprint_customer").assertIsDisplayed()
        assertEquals("no card moves under the finger", before, top(3), 0.5f)
    }
}
