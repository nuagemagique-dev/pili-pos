package dev.nuagemagique.pilipos.feature.settings.fdmtoken

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import dev.nuagemagique.pilipos.ui.components.typeOnKeypad
import dev.nuagemagique.pilipos.ui.text.ProvideUiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.pos_ffi.FdmTokenState

private const val TOKEN = "abcd-efgh-2345-pqrs"

/** The FDM token panel. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
class FdmTokenSectionTest {
    @get:Rule
    val compose = createComposeRule()

    private val catalog = I18nTestSupport.catalog()
    private var state by mutableStateOf(FdmTokenUiState())
    private val sent = mutableListOf<String>()

    private val callbacks =
        FdmTokenCallbacks(
            onEnter = { state = state.copy(entering = true) },
            onConfirm = {
                sent += it
                state = state.copy(entering = false, saved = true, stored = entered)
            },
            onCancel = { state = state.copy(entering = false) },
        )

    private val none = FdmTokenState(present = false, entered = false, changedAt = null, changedBy = null)
    private val entered = FdmTokenState(present = true, entered = true, changedAt = "2026-12-22 13:05:00", changedBy = "Alice")

    private fun show(
        stored: FdmTokenState,
        language: AppLanguage = AppLanguage.FR,
    ) {
        state = FdmTokenUiState(manager = true, stored = stored)
        compose.setContent {
            PiliTheme {
                ProvideUiText(language, catalog) {
                    Column(Modifier.verticalScroll(rememberScrollState())) { FdmTokenSection(state, callbacks) }
                }
            }
        }
        compose.waitForIdle()
    }

    @Test
    fun aTypedTokenIsSentOnceAndNeverShownAgain() {
        show(none)
        compose.onNodeWithTag("fdm_token_state").assertTextContains("Aucun jeton", substring = true)

        compose.onNodeWithTag("fdm_token_enter").performClick()
        compose.typeOnKeypad(TOKEN, "fdm_token_input")
        compose.onNodeWithTag("fdm_token_input_confirm").assertIsEnabled().performClick()
        compose.waitForIdle()

        assertEquals(listOf(TOKEN), sent)
        compose.onAllNodesWithText(TOKEN, substring = true).assertCountEquals(0)
        // 13:05 UTC is 14:05 in Brussels.
        compose.onNodeWithTag("fdm_token_state").assertTextContains("14:05", substring = true)
        compose.onNodeWithTag("fdm_token_state").assertTextContains("Alice", substring = true)

        // Opened again, the keypad is empty.
        compose.onNodeWithTag("fdm_token_enter").performClick()
        compose.onAllNodesWithText(TOKEN, substring = true).assertCountEquals(0)
        compose.onNodeWithTag("fdm_token_input_confirm").assertIsNotEnabled()
    }

    @Test
    fun aTokenThatIsTooShortCannotBeConfirmed() {
        show(none)
        compose.onNodeWithTag("fdm_token_enter").performClick()
        compose.typeOnKeypad("abcd-efgh", "fdm_token_input")
        compose.onNodeWithTag("fdm_token_input_confirm").assertIsNotEnabled()
    }

    @Test
    fun theTokenOfTheInstallationIsSaidSoInEnglish() {
        show(none.copy(present = true), AppLanguage.EN)
        compose.onNodeWithTag("fdm_token_state").assertTextEquals("Token brought by the installation.")
    }
}
