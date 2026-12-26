package dev.nuagemagique.pilipos.platform.update

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextContains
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
import java.io.File

@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w960dp-h540dp-mdpi")
class UpdateScreenTest {
    @get:Rule
    val compose = createComposeRule()

    private val installed = InstalledInfo("1.0.1", 101, "f".repeat(40))
    private val verified = verifiedOf(File("x.apk"))
    private val base = UpdateUiState(installed = installed, checked = true)

    private fun show(
        state: UpdateUiState,
        actions: UpdateActions = UpdateActions(),
    ) {
        compose.setContent { PiliTheme { UpdateContent(state, actions) } }
        compose.waitForIdle()
    }

    private fun tag(name: String) = compose.onNodeWithTag(name).performScrollTo()

    @Test
    fun theRootShowsTheInstalledVersionAndSha1() {
        show(base)
        compose.onNodeWithTag("update_root").assertIsDisplayed()
        tag("update_installed").assertIsDisplayed()
        tag("update_installed_sha1").assertTextContains("f".repeat(40), substring = true)
    }

    @Test
    fun theAccessKeyButtonOpensTheKeypad() {
        compose.setContent {
            PiliTheme { ProvideUiText(AppLanguage.FR, I18nTestSupport.catalog()) { UpdateContent(base, UpdateActions()) } }
        }
        tag("update_token").performClick()
        compose.onNodeWithTag("update_token_dialog").assertIsDisplayed()
    }

    @Test
    fun aMissingShaShowsUnknown() {
        show(base.copy(installed = installed.copy(apkSha1 = null)))
        tag("update_installed_sha1").assertIsDisplayed()
    }

    @Test
    fun everyPhaseRenders() {
        var state by mutableStateOf(base)
        compose.setContent { PiliTheme { UpdateContent(state, UpdateActions()) } }
        listOf(
            UpdatePhase.Idle,
            UpdatePhase.Checking("ghcr"),
            UpdatePhase.NoStick,
            UpdatePhase.Verified(verified),
            UpdatePhase.Refused(UpdateRefusal(UpdateRefusalCode.NOT_NEWER, "102 is not greater than 102")),
            UpdatePhase.Installing,
            UpdatePhase.InstallFailed(InstallRefusal.SILENT_INSTALL_REFUSED, "status 3"),
            UpdatePhase.InstallFailed(InstallRefusal.BACKUP_FAILED, null),
        ).forEach {
            state = base.copy(phase = it)
            compose.waitForIdle()
            compose.onNodeWithTag("update_root").assertIsDisplayed()
        }
    }

    @Test
    fun aNonManagerSeesOnlyTheGate() {
        show(base.copy(failures = listOf(PreconditionFailure.NOT_MANAGER)))
        tag("update_not_manager").assertIsDisplayed()
        compose.onNodeWithTag("update_check_online").assertDoesNotExist()
        compose.onNodeWithTag("update_install").assertDoesNotExist()
    }

    @Test
    fun theTwoSourceButtonsCallTheirActions() {
        var online = 0
        var usb = 0
        show(base, UpdateActions(onCheckOnline = { online++ }, onFromUsb = { usb++ }))
        tag("update_check_online").assertIsEnabled().performClick()
        tag("update_from_usb").assertIsEnabled().performClick()
        assertEquals(1, online)
        assertEquals(1, usb)
    }

    @Test
    fun theButtonsAreDisabledWhileChecking() {
        show(base.copy(phase = UpdatePhase.Checking("ghcr")))
        tag("update_check_online").assertIsNotEnabled()
        tag("update_from_usb").assertIsNotEnabled()
        tag("update_checking").assertIsDisplayed()
        tag("update_checking_progress").assertIsDisplayed()
    }

    @Test
    fun noStickAsksToInsertOne() {
        show(base.copy(phase = UpdatePhase.NoStick))
        tag("update_no_stick").assertIsDisplayed()
    }

    @Test
    fun aVerifiedUpdateShowsItsFactsAndEnablesInstall() {
        var installs = 0
        show(base.copy(phase = UpdatePhase.Verified(verified)), UpdateActions(onInstall = { installs++ }))
        tag("update_result").assertIsDisplayed()
        tag("update_result_version").assertTextContains("1.2.0", substring = true)
        tag("update_result_sha1").assertTextContains("a".repeat(40), substring = true)
        tag("update_result_signer").assertTextContains("c".repeat(64), substring = true)
        tag("update_install").assertIsEnabled().performClick()
        assertEquals(1, installs)
    }

    @Test
    fun aPreconditionFailureListsItsTextAndDisablesInstall() {
        val failures = listOf(PreconditionFailure.OPEN_ORDER, PreconditionFailure.Z_DUE)
        show(base.copy(phase = UpdatePhase.Verified(verified), failures = failures))
        tag("update_failures").assertIsDisplayed()
        tag("update_failure_open_order").assertIsDisplayed()
        tag("update_failure_z_due").assertIsDisplayed()
        tag("update_install").assertIsNotEnabled()
    }

    @Test
    fun clearingEverythingAsksForAConfirmation() {
        var clears = 0
        show(base.copy(failures = listOf(PreconditionFailure.OPEN_ORDER)), UpdateActions(onClearOrders = { clears++ }))
        tag("update_clear").assertIsEnabled().performClick()
        assertEquals(0, clears)
        compose.onNodeWithTag("confirm_ok").performClick()
        assertEquals(1, clears)
    }

    @Test
    fun clearingIsNotOfferedForAMissingZReport() {
        show(base.copy(failures = listOf(PreconditionFailure.Z_DUE)))
        compose.onNodeWithTag("update_clear").assertDoesNotExist()
    }

    @Test
    fun aClearInProgressShowsALoaderAndAFailureItsMessage() {
        val blocked = base.copy(failures = listOf(PreconditionFailure.OPEN_ORDER))
        var state by mutableStateOf(blocked.copy(clearing = true))
        compose.setContent { PiliTheme { UpdateContent(state, UpdateActions()) } }
        tag("update_clearing").assertIsDisplayed()
        compose.onNodeWithTag("update_clear").assertDoesNotExist()
        state = blocked.copy(notCleared = 1)
        compose.waitForIdle()
        tag("update_clear_failed").assertIsDisplayed()
    }

    @Test
    fun aRefusalShowsItsMessageAndNoInstallButton() {
        show(base.copy(phase = UpdatePhase.Refused(UpdateRefusal(UpdateRefusalCode.SHA256_MISMATCH, "SHA-256 is 00"))))
        tag("update_refusal").assertIsDisplayed()
        tag("update_refusal_text").assertIsDisplayed()
        tag("update_refusal_detail").assertTextContains("SHA-256 is 00", substring = true)
        compose.onNodeWithTag("update_install").assertDoesNotExist()
    }

    @Test
    fun installingHidesTheButtons() {
        show(base.copy(phase = UpdatePhase.Installing))
        tag("update_installing").assertIsDisplayed()
        compose.onNodeWithTag("update_check_online").assertDoesNotExist()
        compose.onNodeWithTag("update_install").assertDoesNotExist()
    }

    @Test
    fun aFailedInstallShowsItsReasonAndNoInstallButton() {
        show(base.copy(phase = UpdatePhase.InstallFailed(InstallRefusal.ENGINE_BUSY, "busy")))
        tag("update_install_failed").assertIsDisplayed()
        tag("update_install_failed_text").assertIsDisplayed()
        compose.onNodeWithTag("update_install").assertDoesNotExist()
    }
}
