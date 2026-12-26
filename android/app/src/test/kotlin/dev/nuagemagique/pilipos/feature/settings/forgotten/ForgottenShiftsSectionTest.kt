package dev.nuagemagique.pilipos.feature.settings.forgotten

import androidx.compose.runtime.Composable
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import com.github.takahirom.roborazzi.captureRoboImage
import dev.nuagemagique.pilipos.feature.settings.SettingsCallbacks
import dev.nuagemagique.pilipos.feature.settings.SettingsContent
import dev.nuagemagique.pilipos.feature.settings.SettingsSlots
import dev.nuagemagique.pilipos.feature.settings.managerState
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import dev.nuagemagique.pilipos.ui.fdm.FdmUiState
import dev.nuagemagique.pilipos.ui.scaffold.HeaderActions
import dev.nuagemagique.pilipos.ui.scaffold.HeaderArea
import dev.nuagemagique.pilipos.ui.scaffold.HeaderUiState
import dev.nuagemagique.pilipos.ui.scaffold.PosScaffoldContent
import dev.nuagemagique.pilipos.ui.scaffold.assertMinimumSizes
import dev.nuagemagique.pilipos.ui.scaffold.forgottenShift
import dev.nuagemagique.pilipos.ui.text.ProvideUiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The panel "Départs oubliés" of Config, Équipe, and its pad, at 1920 x 1080 dp. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
class ForgottenShiftsSectionTest {
    @get:Rule
    val compose = createComposeRule()

    private val catalog = I18nTestSupport.catalog()
    private val calls = mutableListOf<Any>()

    private val still = forgottenShift()
    private val signed =
        forgottenShift(
            id = 9L,
            name = "Dominique Lefebvre-Martin",
            startedAt = "2026-12-19T10:58:00Z",
            endedAt = "2026-12-20T09:03:00Z",
            leftAt = "2026-12-19T22:15:00Z",
        )
    private val toComplete =
        forgottenShift(id = 7L, name = "Chen", startedAt = "2026-12-12T17:00:00Z", endedAt = "2026-12-13T16:55:00Z")

    private fun show(
        state: ForgottenShiftsUiState,
        overlay: @Composable () -> Unit = {},
    ) {
        val slots = SettingsSlots(forgottenShifts = { ForgottenShiftsSection(state, onEdit = { calls += it }) })
        compose.setContent {
            PiliTheme {
                ProvideUiText(AppLanguage.FR, catalog) {
                    PosScaffoldContent(
                        header = HeaderUiState(area = HeaderArea.SETTINGS, userName = "Alice", roleKey = "role_admin", isManager = true),
                        actions = HeaderActions(),
                        fdm = FdmUiState(connected = true),
                        onCheckFdm = {},
                        training = false,
                        clock = "10:01",
                        overlay = { overlay() },
                    ) { SettingsContent(managerState(), SettingsCallbacks(), slots = slots) }
                }
            }
        }
        compose.waitForIdle()
    }

    private fun capture(name: String) {
        compose.waitForIdle()
        compose.onRoot().captureRoboImage("src/test/screenshots/forgottenshift/$name.png")
    }

    @Test
    fun eachLineSaysWhenAndWhatIsMissing() {
        show(ForgottenShiftsUiState(listOf(still, signed, toComplete)))
        compose.onNodeWithTag("forgotten_shift_7").performScrollTo()

        compose.onNodeWithText("Arrivée 25/12 18:02 · Encore en service", useUnmergedTree = true).assertExists()
        compose.onNodeWithText("Arrivée 19/12 11:58 · Départ signé 20/12 10:03", useUnmergedTree = true).assertExists()
        compose.onNodeWithTag("forgotten_shift_11_hour", useUnmergedTree = true).assertTextEquals("À compléter")
        compose.onNodeWithTag("forgotten_shift_9_hour", useUnmergedTree = true).assertTextEquals("23:15")
        capture("list")
        compose.assertMinimumSizes("forgotten_shifts_section")
        compose.onNodeWithTag("forgotten_shift_9").performClick()

        assertEquals(listOf<Any>(signed), calls)
    }

    @Test
    fun withoutAnyOneQuietLine() {
        show(ForgottenShiftsUiState(emptyList()))

        compose.onNodeWithTag("forgotten_shifts_none").performScrollTo().assertIsDisplayed()
        capture("list_empty")
    }

    @Test
    fun beforeTheAnswerOnlyAnErrorShows() {
        show(ForgottenShiftsUiState(error = "Refusé"))

        compose.onNodeWithTag("forgotten_shifts_none").assertDoesNotExist()
        compose.onNodeWithTag("forgotten_shifts_error").performScrollTo().assertTextEquals("Refusé")
    }

    @Test
    fun thePadStartsOnTheHourAlreadyGiven() {
        show(ForgottenShiftsUiState(listOf(still, signed, toComplete))) {
            ShiftHourEditDialog(ShiftHourEdit(signed), AppLanguage.FR, onConfirm = { calls += it }, onCancel = { calls += "cancel" })
        }

        compose.onNodeWithTag("shift_hour").assertTextEquals("23:15")
        compose.onNode(hasTestTag("shift_hour_confirm").and(hasText("Valider"))).assertIsDisplayed()
        capture("edit")
        compose.onNodeWithTag("numpad_back").performClick()
        compose.onNodeWithTag("numpad_key_0").performClick()
        compose.onNodeWithTag("shift_hour_confirm").performClick()
        compose.onNodeWithTag("shift_hour_cancel").performClick()

        assertEquals(listOf<Any>("23:10", "cancel"), calls)
    }
}
