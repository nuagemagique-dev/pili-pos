package dev.nuagemagique.pilipos.ui.scaffold

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertHasClickAction
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.height
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import dev.nuagemagique.pilipos.ui.fdm.FdmUiState
import dev.nuagemagique.pilipos.ui.text.ProvideUiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The names of the user menu and the PIN dialogs of the header while one tap switches staff. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
class StaffSwitchScaffoldTest {
    @get:Rule
    val compose = createComposeRule()

    private val catalog = I18nTestSupport.catalog()
    private val calls = mutableListOf<String>()
    private var refusal: Throwable? = null

    private val on =
        HeaderUiState(
            area = HeaderArea.TABLES,
            userName = "Anna",
            roleKey = "role_admin",
            isManager = true,
            staffSwitch = true,
            pinNeedsCurrent = true,
        )
    private var header by mutableStateOf(on)

    private val actions =
        HeaderActions(
            onSwitchTo = { calls += "switch:$it" },
            pin =
                HeaderPinActions(
                    onSubmit = {
                        calls += "new:$it"
                        header = header.copy(pinConfirming = true)
                    },
                    onCurrentPin = { calls += "current:$it" },
                    describeError = { "refus:${it.message}" },
                    onDone = { calls += "done" },
                    onCancel = { calls += "cancel" },
                ),
            endShiftPin =
                EndShiftPinActions(
                    onSubmit = {
                        calls += "end:$it"
                        refusal?.let { failure -> throw failure }
                    },
                    onCancel = { calls += "cancel-end" },
                ),
        )

    private fun show(state: HeaderUiState) {
        header = state
        compose.setContent {
            PiliTheme {
                ProvideUiText(AppLanguage.FR, catalog) {
                    PosScaffoldContent(
                        header = header,
                        actions = actions,
                        fdm = FdmUiState(connected = true),
                        onCheckFdm = {},
                        training = false,
                        clock = "14:05",
                    ) {}
                }
            }
        }
        compose.waitForIdle()
    }

    private fun type(pin: String) {
        pin.forEach { compose.onNodeWithTag("numpad_key_$it").performClick() }
        compose.waitForIdle()
    }

    @Test
    fun theMenuListsTheNamesAboveTheOtherRowsAndATapSwitches() {
        show(on.copy(userMenuOpen = true, switchTo = listOf(StaffName("1", "Bob"), StaffName("2", "Chen"))))

        compose.onNodeWithText("Passer la main à").assertIsDisplayed()
        val row = compose.onNodeWithTag("user_menu_switch_1").assertHasClickAction().getUnclippedBoundsInRoot()
        assertTrue(row.height >= 48.dp)
        assertTrue(row.bottom <= compose.onNodeWithTag("user_menu_pin").getUnclippedBoundsInRoot().top)

        compose.onNodeWithTag("user_menu_switch_2").performClick()

        assertEquals(listOf("switch:2"), calls)
    }

    @Test
    fun withManyPeopleOnShiftTheRowsUnderTheNamesStayOnTheScreen() {
        show(on.copy(userMenuOpen = true, switchTo = (1..20).map { StaffName("$it", "Personne $it") }))

        compose.onNodeWithTag("user_menu_lock").assertIsDisplayed()
        assertTrue(compose.onNodeWithTag("user_menu_lock").getUnclippedBoundsInRoot().bottom <= 1080.dp)
    }

    @Test
    fun withTheOptionOffTheMenuHasNoNames() {
        show(on.copy(staffSwitch = false, userMenuOpen = true))

        compose.onNodeWithText("Passer la main à").assertDoesNotExist()
        compose.onNodeWithTag("user_menu_end_shift").assertIsDisplayed()
    }

    @Test
    fun theActiveNameStaysReadableAsText() {
        show(on)

        compose.onNodeWithTag("header_user_name", useUnmergedTree = true).assertIsDisplayed().assertTextEquals("Anna")
        compose.onNodeWithTag("header_user_role", useUnmergedTree = true).assertIsDisplayed()
    }

    @Test
    fun theEndOfShiftDialogSubmitsThePin() {
        show(on.copy(endShiftPinOpen = true))

        compose.onNodeWithTag("end_shift_pin_dialog").assertIsDisplayed()
        type("1234")

        assertEquals(listOf("end:1234"), calls)
    }

    @Test
    fun aRefusedPinStaysOnTheEndOfShiftPad() {
        refusal = IllegalStateException("pin_wrong")
        show(on.copy(endShiftPinOpen = true))

        type("0000")

        compose.onNodeWithText("refus:pin_wrong").assertIsDisplayed()
        compose.onNodeWithTag("pin_cancel").performClick()
        assertEquals(listOf("end:0000", "cancel-end"), calls)
    }

    @Test
    fun theOwnPinIsChosenTwiceThenTheCurrentOneIsAsked() {
        show(on.copy(pinOpen = true))

        type("4321")
        type("4321")
        compose.onNodeWithText("Confirmez avec votre PIN actuel", substring = true).assertIsDisplayed()
        assertEquals(listOf("new:4321"), calls)

        type("1234")
        assertEquals(listOf("new:4321", "current:1234", "done"), calls)
    }
}
