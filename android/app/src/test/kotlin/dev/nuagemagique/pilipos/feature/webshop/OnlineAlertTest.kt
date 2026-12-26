package dev.nuagemagique.pilipos.feature.webshop

import androidx.compose.foundation.layout.Box
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.click
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.height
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
import uniffi.pos_ffi.AcceptChoices
import uniffi.pos_ffi.AcceptFrom
import uniffi.pos_ffi.Attention

/** What the alert of a new online order shows and what its buttons call. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
class OnlineAlertTest {
    @get:Rule
    val compose = createComposeRule()

    private val catalog = I18nTestSupport.catalog()
    private val tapped = mutableListOf<String>()
    private val callbacks =
        OnlineAlertCallbacks(
            onPickMinutes = { tapped += "minutes:$it" },
            onAccept = { tapped += "accept" },
            onReject = { tapped += "reject" },
            onPickReason = { tapped += "reason:${it.name}" },
            onConfirmReject = { tapped += "confirm" },
            onKeepOrder = { tapped += "keep" },
            onLater = { tapped += "later" },
            onSeeBoard = { tapped += "board" },
        )

    private val order =
        webshopOrder(1, number = "A1B2C", createdAt = "2026-10-09T10:28:00Z").copy(
            answerBy = "2026-10-09T10:32:10Z",
            acceptChoices = AcceptChoices(AcceptFrom.NOW, listOf(15L, 30L), proposed = 15L),
        )
    private val base = OnlineAlertState(order = order, now = NOW)

    private fun show(state: OnlineAlertState) {
        compose.setContent { PiliTheme { ProvideUiText(AppLanguage.FR, catalog) { Box { OnlineAlert(state, callbacks) } } } }
        compose.waitForIdle()
    }

    private fun node(tag: String) = compose.onNodeWithTag(tag)

    @Test
    fun itShowsTheOrderTheCountdownAndTheThreeAnswers() {
        show(base.copy(more = 2))

        node("online_alert").assertIsDisplayed()
        node("online_alert_order_number").assertTextEquals("#A1B2C")
        node("online_alert_countdown").assertTextEquals("Répondez avant 12:32 · 2:10")
        node("online_alert_more").assertTextEquals("Encore 2 en attente")
        node("online_alert_accept").assertTextEquals("Accepter · prête à 12:45")
        node("online_alert_minutes_30").performClick()
        node("online_alert_accept").performClick()
        node("online_alert_later").performClick()
        node("online_alert_reject").performClick()

        assertEquals(listOf("minutes:30", "accept", "later", "reject"), tapped)
    }

    @Test
    fun everyTimeToPromiseShowsItsClock() {
        show(base)
        node("online_alert_minutes_15").assertTextEquals("15 min", "12:45").assertIsSelected()
        node("online_alert_minutes_30").assertTextEquals("30 min", "13:00").assertIsNotSelected()
        compose.onNodeWithText("Prête à quelle heure ?").assertIsDisplayed()
        node("online_alert_time_fixed").assertDoesNotExist()
    }

    @Test
    fun anOrderWithItsTimeOffersThatTimeAndLaterOnes() {
        val later = AcceptChoices(AcceptFrom.PROMISED, listOf(0L, 10L, 20L, 30L, 40L, 50L, 60L), proposed = 0L)
        show(base.copy(order = order.copy(acceptChoices = later, confirmedTime = "2026-10-09T11:00:00Z"), minutes = 60L))

        node("online_alert_minutes_0").assertTextEquals("Prévue", "13:00").assertIsNotSelected()
        node("online_alert_minutes_10").assertTextEquals("+10 min", "13:10").performClick()
        node("online_alert_minutes_60").assertTextEquals("+60 min", "14:00").assertIsSelected()
        node("online_alert_accept").assertTextEquals("Accepter · prête à 14:00")
        assertEquals(listOf("minutes:10"), tapped)
    }

    @Test
    fun aSourceThatTakesNoOtherTimeSaysSo() {
        val fixed = order.copy(source = "takeaway", acceptChoices = null, confirmedTime = "2026-10-09T11:00:00Z")
        show(base.copy(order = fixed))

        node("online_alert_time_fixed").assertTextEquals("L’heure est fixée par Takeaway.com.")
        compose.onNodeWithText("Prête à quelle heure ?").assertDoesNotExist()
        node("online_alert_accept").assertTextEquals("Accepter · prête à 13:00")
    }

    @Test
    fun withoutADeadlineItSaysHowLongTheOrderWaitsAndAfterItThatItIsPast() {
        show(base.copy(order = order.copy(answerBy = "2026-10-09T10:29:00Z")))
        node("online_alert_countdown").assertTextEquals("Délai de réponse dépassé depuis 12:29")
        assertEquals("0:09", minutesAndSeconds(9))
        assertEquals("10:00", minutesAndSeconds(600))
    }

    @Test
    fun aTapBesideTheAlertDoesNotLoseTheOrder() {
        show(base)

        node("pili_dialog_scrim").performTouchInput { click(Offset(4f, 4f)) }

        assertEquals(emptyList<String>(), tapped)
        node("online_alert").assertIsDisplayed()
    }

    @Test
    fun anOrderToCheckLeadsToTheBoardInsteadOfBeingAccepted() {
        val review = webshopState(1, "pending", resolution = "review", attention = listOf(Attention.NoItems))
        show(base.copy(order = order.copy(webshop = review)))

        node("online_alert_accept").assertDoesNotExist()
        node("online_alert_minutes_15").assertDoesNotExist()
        node("online_alert_see").assertTextEquals("Voir la commande").performClick()

        assertEquals(listOf("board"), tapped)
    }

    @Test
    fun anApprenticeReadsWhoMayAnswer() {
        show(base.copy(canTakePayment = false))

        node("online_alert_cashier_only").assertTextEquals("Réservé au serveur ou au gérant")
        node("online_alert_accept").assertIsNotEnabled()
        node("online_alert_reject").assertIsNotEnabled()
        node("online_alert_later").assertIsEnabled()
    }

    @Test
    fun theRefusalAsksForAReason() {
        show(base.copy(refusing = true))

        node("confirm_ok").assertIsNotEnabled()
        node("webshop_reject_reason_closed").performClick()
        node("confirm_cancel").performClick()

        assertEquals(listOf("reason:CLOSED", "keep"), tapped)
    }

    @Test
    fun aLongOrderNeverPushesTheButtonsOffTheScreen() {
        show(base.copy(order = order.copy(items = List(40) { item("Article $it", notes = "sans sel") })))

        val accept = node("online_alert_accept").assertIsDisplayed().getUnclippedBoundsInRoot()
        assertTrue("inside the 1080 dp of the screen", accept.bottom <= 1080.dp)
        assertTrue("a 72 dp touch target", accept.height >= 72.dp)
    }
}
