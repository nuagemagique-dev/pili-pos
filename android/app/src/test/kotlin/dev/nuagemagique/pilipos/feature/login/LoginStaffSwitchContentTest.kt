package dev.nuagemagique.pilipos.feature.login

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import dev.nuagemagique.pilipos.ui.text.ProvideUiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** "Terminer un service" under the tiles of the login screen, only while one tap switches staff. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
class LoginStaffSwitchContentTest {
    @get:Rule
    val compose = createComposeRule()

    private val catalog = I18nTestSupport.catalog()
    private var picks = 0

    private val on =
        LoginUiState(
            users = listOf(admin, cashier, waiterNoPin),
            shifts = listOf(shift(CASHIER_INSZ)),
            staffSwitch = true,
            ready = setOf(CASHIER_INSZ),
        )

    private fun show(state: LoginUiState) {
        compose.setContent {
            PiliTheme {
                ProvideUiText(AppLanguage.FR, catalog) { LoginContent(state, LoginCallbacks(onEndShiftPick = { picks += 1 })) }
            }
        }
        compose.waitForIdle()
    }

    @Test
    fun theButtonIsOfferedNextToTheStartOfAShift() {
        show(on)

        compose.onNodeWithTag("login_pick").assertIsDisplayed()
        compose.onNodeWithTag("login_end_shift_pick").assertTextEquals("Terminer un service").performClick()

        assertEquals(1, picks)
    }

    @Test
    fun whilePickingTheScreenAsksWhoEndsAndOffersTheWayBack() {
        show(on.copy(endShiftPick = true))

        compose.onNodeWithText("Qui termine son service ?").assertIsDisplayed()
        compose.onNodeWithTag("login_pick").assertDoesNotExist()
        compose.onNodeWithTag("login_end_shift_pick").assertTextEquals("Retour")
    }

    @Test
    fun withTheOptionOffTheButtonDoesNotShow() {
        show(on.copy(staffSwitch = false, ready = emptySet()))

        compose.onNodeWithTag("login_end_shift_pick").assertDoesNotExist()
        compose.onNodeWithTag("login_pick").assertIsDisplayed()
    }

    @Test
    fun withNobodyOnShiftThereIsNoShiftToEnd() {
        show(on.copy(shifts = emptyList(), shiftsLoaded = true))

        compose.onNodeWithTag("login_end_shift_pick").assertDoesNotExist()
    }
}
