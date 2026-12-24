package dev.nuagemagique.pilipos.handheld

import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onRoot
import com.github.takahirom.roborazzi.ExperimentalRoborazziApi
import com.github.takahirom.roborazzi.RoborazziOptions
import com.github.takahirom.roborazzi.RoborazziTaskType
import com.github.takahirom.roborazzi.captureRoboImage
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import dev.nuagemagique.pilipos.ui.fdm.FdmUiState
import dev.nuagemagique.pilipos.ui.scaffold.DeviceLights
import dev.nuagemagique.pilipos.ui.scaffold.FakeProbe
import dev.nuagemagique.pilipos.ui.scaffold.HeaderActions
import dev.nuagemagique.pilipos.ui.scaffold.HeaderArea
import dev.nuagemagique.pilipos.ui.scaffold.HeaderUiState
import dev.nuagemagique.pilipos.ui.scaffold.PosScaffoldContent
import dev.nuagemagique.pilipos.ui.scaffold.StatusLights
import dev.nuagemagique.pilipos.ui.text.ProvideUiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.pos_ffi.HandheldPaymentState

/**
 * Pictures of the waiter handhelds page at 1920 x 1080 dp, in the frame of the till. Always recorded, with the test
 * reports: this source set is only built in CI, which has no goldens to compare with.
 */
@OptIn(ExperimentalRoborazziApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
class HandheldScreenshotTest {
    @get:Rule
    val rule = createComposeRule()

    private val header = HeaderUiState(area = HeaderArea.SETTINGS, userName = "Alice Dupont", roleKey = "role_admin", isManager = true)
    private val connected = FdmUiState(connected = true)

    private fun shoot(
        state: HandheldUiState,
        file: String,
        language: AppLanguage = AppLanguage.FR,
    ) {
        val catalog = I18nTestSupport.catalog()
        rule.setContent {
            PiliTheme {
                ProvideUiText(language, catalog) {
                    PosScaffoldContent(
                        header = header,
                        actions = HeaderActions(),
                        fdm = connected,
                        onCheckFdm = {},
                        training = false,
                        clock = "19:42",
                        lights = { StatusLights(connected, DeviceLights(FakeProbe()), hubriseVisible = false) },
                        overlay = { HandheldDialogs(state, HandheldCallbacks()) },
                    ) {
                        HandheldContent(state, HandheldCallbacks())
                    }
                }
            }
        }
        rule.waitForIdle()
        rule.onRoot().captureRoboImage("build/reports/handheld-screenshots/$file", RoborazziOptions(taskType = RoborazziTaskType.Record))
    }

    private val page = HandheldUiState(manager = true, status = handheldStatus(), now = NOW)

    @Test
    fun settings() = shoot(page.copy(worldlineProposed = true, linked = "Terrasse 1"), "handheld_settings.png")

    @Test
    fun code() =
        shoot(
            page.copy(pairing = HandheldPairing.Showing("Terrasse 2", modules(), NOW.plusSeconds(247), 247)),
            "handheld_code.png",
        )

    @Test
    fun codeExpired() = shoot(page.copy(pairing = HandheldPairing.Showing("Terrasse 2", null, NOW, 0)), "handheld_code_expired.png")

    @Test
    fun name() = shoot(page.copy(pairing = HandheldPairing.Naming), "handheld_name.png")

    @Test
    fun revoke() = shoot(page.copy(question = HandheldQuestion.Revoke(device(2, "Terrasse 1"))), "handheld_revoke.png")

    @Test
    fun payments() =
        shoot(
            page.copy(payments = HandheldPaymentState.entries.mapIndexed { at, state -> handheldPayment(at + 1L, state) }),
            "handheld_payments.png",
        )

    @Test
    fun resolve() = shoot(page.copy(resolving = HandheldResolving.Asking(handheldPayment())), "handheld_resolve.png")

    @Test
    fun resolvePin() =
        shoot(
            page.copy(resolving = HandheldResolving.Pin(handheldPayment(), HandheldOutcome.Charged("WL-55", HandheldCard.VISA))),
            "handheld_resolve_pin.png",
        )

    @Test
    fun simulatorInChinese() =
        shoot(
            page.copy(status = handheldStatus(simulator = true, provider = PROVIDER_SIMULATOR)),
            "handheld_simulator_zh.png",
            AppLanguage.ZH,
        )

    @Test
    fun offAndEmpty() = shoot(page.copy(status = handheldStatus(enabled = false, devices = emptyList())), "handheld_off.png")

    @Test
    fun refused() =
        shoot(
            page.copy(
                status =
                    handheldStatus(
                        listening = null,
                        provider = PROVIDER_WORLDLINE,
                        accepted = true,
                        devices =
                            (1L..5L).map {
                                device(it)
                            },
                    ),
                refusal = HandheldPanel.Switch to I18nTestSupport.catalog().text(REFUSED, AppLanguage.FR),
            ),
            "handheld_refused.png",
        )

    private companion object {
        val REFUSED = R.string.hht_off_refused_payment
    }
}
