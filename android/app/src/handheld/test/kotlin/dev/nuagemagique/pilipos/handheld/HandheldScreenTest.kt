package dev.nuagemagique.pilipos.handheld

import androidx.compose.foundation.layout.Box
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.assertWidthIsAtLeast
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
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
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
class HandheldScreenTest {
    @get:Rule
    val compose = createComposeRule()

    private val taps = mutableListOf<String>()
    private val callbacks =
        HandheldCallbacks(
            onBack = { taps += "back" },
            onRetry = { taps += "retry" },
            onSwitch = { taps += "switch" },
            onProvider = { taps += "provider:$it" },
            onAcceptTrial = { taps += "accept" },
            onPair = { taps += "pair" },
            onName = { taps += "name:$it" },
            onNewCode = { taps += "new" },
            onCancelPairing = { taps += "cancel" },
            onRevoke = { taps += "revoke:${it.id}" },
            onShowRevoked = { taps += "revoked" },
            onAnswer = { taps += "answer:$it" },
        )

    private fun show(
        state: HandheldUiState,
        language: AppLanguage = AppLanguage.FR,
    ) {
        val catalog = I18nTestSupport.catalog()
        compose.setContent {
            PiliTheme {
                ProvideUiText(language, catalog) {
                    Box {
                        HandheldContent(state, callbacks)
                        HandheldDialogs(state, callbacks)
                    }
                }
            }
        }
    }

    private fun page(change: HandheldUiState.() -> HandheldUiState = { this }) =
        HandheldUiState(manager = true, status = handheldStatus(), now = NOW).change()

    private fun tap(tag: String) = compose.onNodeWithTag(tag).performClick()

    private fun inDevice(
        id: Long,
        text: String,
    ) = compose.onNode(hasText(text) and hasAnyAncestor(hasTestTag("handheld_device_$id"))).assertIsDisplayed()

    @Test
    fun theStatusIsShown() {
        show(page())
        compose.onNodeWithTag("handheld_switch").assertIsOn()
        compose.onNodeWithTag("handheld_address").assertTextEquals("Écoute sur 192.168.1.20:8743")
        inDevice(1, "Connecté")
        inDevice(1, "N° VC23446L70121")
        inDevice(1, "Relié le 22/12/2026")
        inDevice(2, "N° VC23446L70122 · saisi à la main")
        inDevice(2, "Vu à 19:36")
        compose.onNodeWithTag("handheld_simulator").assertDoesNotExist()
        compose.onNodeWithTag("handheld_provider_simulator").assertDoesNotExist()
        listOf("handheld_back", "handheld_switch", "handheld_pair", "handheld_revoke_2").forEach(::tap)
        assertEquals(listOf("back", "switch", "pair", "revoke:2"), taps)
    }

    @Test
    fun withoutANetworkThePageSaysSo() {
        show(page { copy(status = handheldStatus(listening = null)) })
        compose.onNodeWithTag("handheld_address").assertTextContains("Le réseau n’est pas disponible", substring = true)
    }

    @Test
    fun theSimulatorBuildCannotBeMissed() {
        show(page { copy(status = handheldStatus(simulator = true)) }, AppLanguage.EN)
        compose.onNodeWithTag("handheld_simulator").assertIsDisplayed()
        tap("handheld_provider_simulator")
        assertEquals(listOf("provider:simulator"), taps)
    }

    @Test
    fun theUnvalidatedProviderWarnsUntilAndAfterItIsAccepted() {
        show(page { copy(worldlineProposed = true) })
        compose.onNodeWithTag("handheld_unvalidated").assertIsDisplayed()
        tap("handheld_accept")
        assertEquals(listOf("accept"), taps)
    }

    @Test
    fun anAcceptedTrialKeepsItsWarning() {
        show(page { copy(status = handheldStatus(provider = PROVIDER_WORLDLINE, accepted = true)) })
        compose.onNodeWithTag("handheld_unvalidated").assertIsDisplayed()
        compose.onNodeWithTag("handheld_accept").assertDoesNotExist()
    }

    @Test
    fun fiveHandheldsAreTheMost() {
        val devices = (1L..5L).map { device(it) } + device(6, "Ancien", revoked = true)
        show(page { copy(status = handheldStatus(devices = devices)) })
        compose.onNodeWithTag("handheld_pair").assertIsNotEnabled()
        compose.onNodeWithTag("handheld_pair_limit").assertIsDisplayed()
        compose.onNodeWithTag("handheld_device_6").assertDoesNotExist()
        tap("handheld_show_revoked")
        assertEquals(listOf("revoked"), taps)
    }

    @Test
    fun revokedHandheldsAndOldOnesAreTold() {
        val devices = listOf(device(1, seen = "2026-12-20T10:00:00Z"), device(2, seen = null), device(3, revoked = true))
        show(page { copy(status = handheldStatus(devices = devices), showRevoked = true) })
        inDevice(1, "Vu le 20/12 11:00")
        inDevice(2, "Jamais vu")
        inDevice(3, "Retiré")
        compose.onNodeWithTag("handheld_revoke_3").assertDoesNotExist()
    }

    @Test
    fun theCodeIsLargeAndCanBeGivenUp() {
        show(page { copy(pairing = HandheldPairing.Showing("Terrasse 2", modules(), NOW.plusSeconds(247), 247)) })
        compose.onNodeWithTag("qr_canvas").assertWidthIsAtLeast(400.dp)
        compose.onNodeWithTag("handheld_code_left").assertTextEquals("Valable encore 4:07")
        compose.onNodeWithTag("handheld_code_new").assertDoesNotExist()
        // The code, its countdown and the button stand one under the other, inside the screen.
        val code = compose.onNodeWithTag("qr_canvas").getUnclippedBoundsInRoot()
        val left = compose.onNodeWithTag("handheld_code_left").getUnclippedBoundsInRoot()
        val cancel = compose.onNodeWithTag("handheld_code_cancel").getUnclippedBoundsInRoot()
        val places = listOf(0.dp, code.top, code.bottom, left.top, left.bottom, cancel.top, cancel.bottom, 1080.dp)
        assertEquals(places.sorted(), places)
        tap("handheld_code_cancel")
        assertEquals(listOf("cancel"), taps)
    }

    @Test
    fun anExpiredCodeIsGoneAndANewOneOffered() {
        show(page { copy(pairing = HandheldPairing.Showing("Terrasse 2", null, NOW, 0)) })
        compose.onNodeWithTag("qr_canvas").assertDoesNotExist()
        compose.onNodeWithTag("handheld_code_expired").assertIsDisplayed()
        tap("handheld_code_new")
        assertEquals(listOf("new"), taps)
    }

    @Test
    fun theNameIsTypedOnTheKeyboardOfTheTill() {
        show(page { copy(pairing = HandheldPairing.Naming) })
        tap("handheld_name_key_B")
        tap("handheld_name_confirm")
        assertEquals(listOf("name:B"), taps)
    }

    @Test
    fun revokingIsConfirmed() {
        show(page { copy(question = HandheldQuestion.Revoke(device(2, "Terrasse 1"))) })
        compose.onNode(hasText("Retirer «\u00a0Terrasse 1\u00a0»\u00a0?")).assertIsDisplayed()
        tap("confirm_ok")
        tap("confirm_cancel")
        assertEquals(listOf("answer:true", "answer:false"), taps)
    }

    @Test
    fun refusalsShowInTheirPanelAndTheLinkedNameToo() {
        show(page { copy(refusal = HandheldPanel.Switch to "Impossible", linked = "Terrasse 2") })
        compose.onNodeWithTag("handheld_switch_error").assertTextEquals("Impossible")
        compose.onNodeWithTag("handheld_provider_error").assertDoesNotExist()
        compose.onNodeWithTag("handheld_linked").assertTextEquals("«\u00a0Terrasse 2\u00a0» est relié")
    }

    @Test
    fun loadingAndFailure() {
        show(HandheldUiState(manager = true, loadError = "Moteur indisponible"))
        compose.onNodeWithTag("handheld_load_error").assertTextEquals("Moteur indisponible")
        tap("handheld_retry")
        assertEquals(listOf("retry"), taps)
    }

    @Test
    fun beforeTheFirstAnswerThePanelsAreGrey() {
        show(HandheldUiState(manager = true))
        compose.onNodeWithTag("handheld_loading").assertIsDisplayed()
        compose.onNodeWithTag("handheld_pair").assertDoesNotExist()
    }

    @Test
    fun onlyAManagerSeesThePage() {
        show(HandheldUiState(manager = false, status = handheldStatus()))
        compose.onNodeWithTag("handheld_managers_only").assertIsDisplayed()
        compose.onNodeWithTag("handheld_switch").assertDoesNotExist()
    }

    @Test
    fun anySizeOfCodeIsAtLeast400Wide() {
        for (modules in listOf(21, 29, 49, 61, 92, 93, 177)) {
            val side = pairingModuleSize(modules).value * (modules + 8)
            assertEquals("$modules modules: $side", true, side >= 400f && side < 400f + modules + 8)
        }
    }
}
