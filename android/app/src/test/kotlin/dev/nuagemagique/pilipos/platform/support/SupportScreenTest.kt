package dev.nuagemagique.pilipos.platform.support

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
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
class SupportScreenTest {
    @get:Rule
    val compose = createComposeRule()

    private val catalog = I18nTestSupport.catalog()
    private val taps = mutableListOf<String>()
    private val callbacks =
        SupportCallbacks(onStart = { taps += "start" }, onShow = { taps += "show" }, onStop = { taps += "stop" })

    private fun show(state: SupportUiState) {
        compose.setContent { PiliTheme { ProvideUiText(AppLanguage.FR, catalog) { SupportContent(state, callbacks) } } }
        compose.waitForIdle()
    }

    private fun tag(name: String) = compose.onNodeWithTag(name).performScrollTo()

    @Test
    fun startWaitsForTheAnswer() {
        show(SupportUiState(available = null))
        tag("support_start").assertIsNotEnabled()
    }

    @Test
    fun anAvailableTillStarts() {
        show(SupportUiState(available = true))
        tag("support_start").performClick()
        assertEquals(listOf("start"), taps)
    }

    @Test
    fun anUnavailableTillSaysSo() {
        show(SupportUiState(available = false))
        tag("support_unavailable").assertIsDisplayed()
        compose.onNodeWithTag("support_start").assertDoesNotExist()
    }

    @Test
    fun aRunningSessionCanBeShownAndStopped() {
        show(SupportUiState(available = true, session = SupportSession("Marie", "2026-12-24T18:00:00Z", canControl = true)))
        tag("support_running").assertIsDisplayed()
        compose.onNodeWithTag("support_view_only").assertDoesNotExist()
        tag("support_show").performClick()
        tag("support_stop").performClick()
        assertEquals(listOf("show", "stop"), taps)
    }

    @Test
    fun aSessionWithoutControlSaysSo() {
        show(SupportUiState(available = true, session = SupportSession("Marie", null, canControl = false)))
        tag("support_view_only").assertIsDisplayed()
    }

    @Test
    fun everyProblemHasItsText() {
        assertEquals(SupportProblem.entries.size, SupportProblem.entries.map(::problemText).toSet().size)
        show(SupportUiState(available = true, problem = problemText(SupportProblem.NOT_OPENED)))
        tag("support_problem").assertIsDisplayed()
    }

    @Test
    fun theBannerStopsTheSession() {
        compose.setContent { PiliTheme { ProvideUiText(AppLanguage.FR, catalog) { SupportBanner("Marie", onStop = { taps += "stop" }) } } }
        compose.onNodeWithTag("support_banner").assertIsDisplayed()
        compose.onNodeWithTag("support_banner_stop").performClick()
        assertEquals(listOf("stop"), taps)
    }
}
