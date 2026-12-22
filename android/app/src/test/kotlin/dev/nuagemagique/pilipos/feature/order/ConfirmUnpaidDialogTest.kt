package dev.nuagemagique.pilipos.feature.order

import androidx.compose.foundation.layout.Box
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import dev.nuagemagique.pilipos.ui.text.ProvideUiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import kotlinx.coroutines.CompletableDeferred
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** "Customer left without paying" without a PIN: the red confirm button (only while one tap switches staff). */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
class ConfirmUnpaidDialogTest {
    @get:Rule
    val compose = createComposeRule()

    private val catalog = I18nTestSupport.catalog()
    private val seen = mutableListOf<String>()
    private val answer = CompletableDeferred<Boolean>()

    private val callbacks =
        OrderCallbacks(
            onDismiss = { seen += "dismiss" },
            onUnpaidConfirm = {
                seen += "confirm"
                answer.await()
            },
            onUnpaidDone = { seen += "done" },
        )

    private fun show() {
        compose.setContent {
            PiliTheme {
                ProvideUiText(AppLanguage.FR, catalog) {
                    Box { OrderDialogs(OrderDialog.CloseUnpaid("Anna", askPin = false), callbacks) }
                }
            }
        }
        compose.waitForIdle()
    }

    private fun tap(tag: String) {
        compose.onNodeWithTag(tag).performClick()
        compose.waitForIdle()
    }

    @Test
    fun aDoubleTapClosesTheSaleOnceAndCompletesTheFlow() {
        show()
        compose.onNodeWithTag("unpaid_confirm_dialog").assertIsDisplayed()
        compose.onNodeWithTag("pin_pad").assertDoesNotExist()
        compose.onNodeWithTag("confirm_ok").assertTextEquals("Clôturer sans paiement")

        tap("confirm_ok")
        tap("confirm_ok")
        answer.complete(true)
        compose.waitForIdle()

        assertEquals(listOf("confirm", "done"), seen)
    }

    @Test
    fun theDialogCannotBeLeftWhileTheSaleIsSigned() {
        show()
        tap("confirm_ok")

        tap("confirm_cancel")

        assertEquals(listOf("confirm"), seen)
    }

    @Test
    fun aRefusalDoesNotCompleteTheFlow() {
        answer.complete(false)
        show()

        tap("confirm_ok")

        assertEquals(listOf("confirm"), seen)
    }

    @Test
    fun cancelChangesNothing() {
        show()

        tap("confirm_cancel")

        assertEquals(listOf("dismiss"), seen)
    }
}
