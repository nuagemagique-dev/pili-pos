package dev.nuagemagique.pilipos.platform.kiosk

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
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

@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w960dp-h540dp-mdpi")
class KioskExitScreenTest {
    @get:Rule
    val compose = createComposeRule()

    private val catalog = I18nTestSupport.catalog()
    private var asked = 0

    private fun show(phase: KioskExitPhase) {
        compose.setContent {
            PiliTheme {
                ProvideUiText(AppLanguage.FR, catalog) { KioskExitContent(phase, KioskExitCallbacks(onAsk = { asked++ })) }
            }
        }
        compose.waitForIdle()
    }

    @Test
    fun theButtonAsksFirst() {
        show(KioskExitPhase.Idle)
        compose.onNodeWithTag("kiosk_exit_pin_dialog").assertDoesNotExist()
        compose.onNodeWithTag("kiosk_exit_button").performScrollTo().performClick()
        assertEquals(1, asked)
    }

    @Test
    fun thePinPadFollowsTheConfirmation() {
        show(KioskExitPhase.AskingPin)
        compose.onNodeWithTag("kiosk_exit_pin_dialog").assertIsDisplayed()
    }
}
