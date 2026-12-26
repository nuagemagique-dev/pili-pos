package dev.nuagemagique.pilipos.ui.scaffold

import androidx.activity.ComponentActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import com.github.takahirom.roborazzi.captureRoboImage
import dev.nuagemagique.pilipos.feature.tables.TablesCallbacks
import dev.nuagemagique.pilipos.feature.tables.TablesContent
import dev.nuagemagique.pilipos.feature.tables.TablesUiState
import dev.nuagemagique.pilipos.feature.tables.table
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import dev.nuagemagique.pilipos.ui.fdm.FdmUiState
import dev.nuagemagique.pilipos.ui.state.ForgottenShiftPrompt
import dev.nuagemagique.pilipos.ui.state.ForgottenShiftStore
import dev.nuagemagique.pilipos.ui.text.ProvideUiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import io.mockk.every
import io.mockk.mockk
import io.mockk.verify
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.time.Instant

/** "Fin de service oubliée" over the tables, at 1920 x 1080 dp. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
class ForgottenShiftDialogTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private val catalog = I18nTestSupport.catalog()
    private val calls = mutableListOf<String>()
    private var prompt by mutableStateOf(ForgottenShiftPrompt(forgottenShift()))

    private fun show(language: AppLanguage = AppLanguage.FR) {
        compose.setContent {
            PiliTheme {
                ProvideUiText(language, catalog) {
                    PosScaffoldContent(
                        header = HeaderUiState(area = HeaderArea.TABLES, userName = "Bob", roleKey = "role_cashier", language = language),
                        actions = HeaderActions(),
                        fdm = FdmUiState(connected = true),
                        onCheckFdm = {},
                        training = false,
                        clock = "10:01",
                        overlay = { ForgottenShiftDialog(prompt, language, onConfirm = { calls += it }, onLater = { calls += "later" }) },
                    ) {
                        val now = Instant.parse("2026-12-26T09:01:00Z")
                        val tables = TablesUiState((1..20).map { table(it) }, now = now, signedIn = true, loaded = true)
                        TablesContent(tables, TablesCallbacks())
                    }
                }
            }
        }
        compose.waitForIdle()
    }

    private fun type(digits: String) = digits.forEach { compose.onNodeWithTag("numpad_key_$it").performClick() }

    private fun capture(name: String) {
        compose.waitForIdle()
        compose.onRoot().captureRoboImage("src/test/screenshots/forgottenshift/$name.png")
    }

    @Test
    fun theHourIsTypedThenConfirmed() {
        show()
        compose
            .onNodeWithText("Bob, vous êtes en service depuis le vendredi 25/12 à 18:02. À quelle heure avez-vous terminé ?")
            .assertIsDisplayed()
        compose.onNodeWithTag("shift_hour_confirm").assertIsNotEnabled()

        type("223")
        compose.onNodeWithTag("shift_hour").assertTextEquals("22:3_")
        compose.onNodeWithTag("shift_hour_confirm").assertIsNotEnabled()
        type("0")
        compose.onNodeWithTag("shift_hour_confirm").assertIsEnabled()
        capture("dialog")
        compose.onNodeWithTag("shift_hour_confirm").performClick()

        assertEquals(listOf("22:30"), calls)
    }

    @Test
    fun aRefusalShowsUnderTheHourUntilAnotherOneIsTyped() {
        show()
        type("1700")
        compose.onNodeWithTag("shift_hour_confirm").performClick()
        prompt = prompt.copy(error = catalog.text("err_shift_left_at_invalid", AppLanguage.FR))
        compose.onNodeWithTag("shift_hour_error").assertIsDisplayed()
        capture("dialog_refused")
        compose.assertMinimumSizes("shift_hour_dialog")

        compose.onNodeWithTag("numpad_back").performClick()

        compose.onNodeWithTag("shift_hour_error").assertDoesNotExist()
    }

    @Test
    fun onlyLaterOrBackClosesIt() {
        show()

        compose.onNodeWithTag("pili_dialog_scrim").performClick()
        assertEquals(emptyList<String>(), calls)
        compose.onNodeWithTag("shift_hour_cancel").performClick()
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.waitForIdle()

        assertEquals(listOf("later", "later"), calls)
    }

    @Test
    fun whileTheDepartureIsSignedNothingCanBeTapped() {
        prompt = prompt.copy(busy = true)
        show()

        type("2230")

        compose.onNodeWithTag("shift_hour").assertTextEquals("__:__")
        compose.onNodeWithTag("shift_hour_confirm").assertIsNotEnabled()
        compose.onNodeWithTag("shift_hour_cancel").assertIsNotEnabled()
    }

    @Test
    fun theOtherLanguagesWriteTheirOwnWeekday() {
        show(AppLanguage.ZH)

        compose.onNodeWithText("Bob，您从 25/12（星期五）18:02 起一直在班。您是几点下班的？").assertIsDisplayed()
        capture("dialog_zh")
        compose.assertMinimumSizes("shift_hour_dialog")
    }

    @Test
    fun theEnglishTextsAreWholeAndLargeEnough() {
        show(AppLanguage.EN)

        compose.onNodeWithText("Friday", substring = true).assertIsDisplayed()
        compose.assertMinimumSizes("shift_hour_dialog")
    }

    @Test
    fun theHostShowsTheQuestionOfTheStore() {
        val shown = MutableStateFlow<ForgottenShiftPrompt?>(null)
        val store = mockk<ForgottenShiftStore>(relaxed = true) { every { this@mockk.prompt } returns shown }
        val entry = mockk<ScaffoldEntryPoint> { every { forgottenShift() } returns store }
        compose.setContent { PiliTheme { ProvideUiText(AppLanguage.FR, catalog) { ForgottenShiftHost(entry, AppLanguage.FR) } } }
        compose.onNodeWithTag("shift_hour_dialog").assertDoesNotExist()

        shown.value = prompt
        compose.waitForIdle()
        type("2230")
        compose.onNodeWithTag("shift_hour_confirm").performClick()
        compose.onNodeWithTag("shift_hour_cancel").performClick()

        verify(exactly = 1) { store.close("22:30") }
        verify(exactly = 1) { store.later() }
    }
}
