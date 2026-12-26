package dev.nuagemagique.pilipos.feature.settings.service

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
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
import uniffi.pos_ffi.ServiceSettings

/** The panel "Service" of the settings screen. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
class ServiceSectionTest {
    @get:Rule
    val compose = createComposeRule()

    private val catalog = I18nTestSupport.catalog()
    private val calls = mutableListOf<Any>()

    private fun show(state: ServiceUiState) {
        compose.setContent {
            PiliTheme {
                ProvideUiText(AppLanguage.FR, catalog) {
                    ServiceSection(state, onReturnToTables = { calls += it }, onWaitMinutes = { calls += it })
                }
            }
        }
        compose.waitForIdle()
    }

    @Test
    fun theStoredChoicesAreMarkedAndATapCallsBack() {
        show(ServiceUiState(ServiceSettings(returnToTables = true, tableWaitMinutes = 30)))

        compose.onNodeWithTag("service_back_on").assertIsSelected()
        compose.onNodeWithTag("service_wait_30").assertIsSelected()
        compose.onNodeWithTag("service_back_off").performClick()
        compose.onNodeWithTag("service_wait_0").performClick()

        assertEquals(listOf<Any>(false, 0L), calls)
    }

    @Test
    fun beforeTheAnswerNothingCanBeChosenAndAnErrorShows() {
        show(ServiceUiState(error = "Refusé"))

        compose.onNodeWithTag("service_back_on").assertDoesNotExist()
        compose.onNodeWithTag("service_error").assertIsDisplayed().assertTextEquals("Refusé")
    }
}
