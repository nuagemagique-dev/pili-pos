package dev.nuagemagique.pilipos.feature.settings.staffswitch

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

/** The panel "Changer de personne d'un appui" of the settings screen. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
class StaffSwitchSectionTest {
    @get:Rule
    val compose = createComposeRule()

    private val catalog = I18nTestSupport.catalog()
    private val calls = mutableListOf<Boolean>()

    private fun show(state: StaffSwitchUiState) {
        compose.setContent {
            PiliTheme {
                ProvideUiText(AppLanguage.FR, catalog) { StaffSwitchSection(state, onEnabled = { calls += it }) }
            }
        }
        compose.waitForIdle()
    }

    @Test
    fun thePanelSaysWhatItDoesAndWhatStillAsksForThePin() {
        show(StaffSwitchUiState())

        compose.onNodeWithTag("staff_switch_section").assertIsDisplayed()
        compose.onNodeWithText("Changer de personne", substring = true).assertIsDisplayed()
        compose.onNodeWithText("Changer un PIN ou lier un badge demande toujours le PIN", substring = true).assertIsDisplayed()
        compose.onNodeWithTag("staff_switch_error").assertDoesNotExist()
    }

    @Test
    fun theTwoChoicesCallBack() {
        show(StaffSwitchUiState())

        compose.onNodeWithTag("staff_switch_on").performClick()
        compose.onNodeWithTag("staff_switch_off").performClick()

        assertEquals(listOf(true, false), calls)
    }

    @Test
    fun aRefusalIsShownInThePanel() {
        show(StaffSwitchUiState(error = "Refusé"))

        compose.onNodeWithTag("staff_switch_error").assertIsDisplayed().assertTextEquals("Refusé")
    }
}
