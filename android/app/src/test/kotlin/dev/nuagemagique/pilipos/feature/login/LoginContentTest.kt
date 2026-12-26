package dev.nuagemagique.pilipos.feature.login

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertHasClickAction
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onChild
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.height
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import dev.nuagemagique.pilipos.ui.components.NumPadKey
import dev.nuagemagique.pilipos.ui.components.assertCalculatorLayout
import dev.nuagemagique.pilipos.ui.text.ProvideUiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.pos_ffi.User
import java.time.Instant

@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
class LoginContentTest {
    @get:Rule
    val compose = createComposeRule()

    private val catalog = I18nTestSupport.catalog()

    private val tapped = mutableListOf<User>()
    private val pinKeys = mutableListOf<NumPadKey>()
    private val inszKeys = mutableListOf<NumPadKey>()
    private val calls = mutableListOf<String>()
    private val submitted = mutableListOf<String>()

    private val callbacks =
        LoginCallbacks(
            onTile = { tapped += it },
            onPickList = { calls += "pick-list" },
            pin =
                PinCallbacks(
                    onKey = { pinKeys += it },
                    onBack = { calls += "pin-back" },
                    onShiftMode = { calls += "shift-mode-$it" },
                    onLogin = { calls += "pin-login" },
                    onEndShift = { calls += "end-shift" },
                ),
            insz =
                InszCallbacks(
                    onToggle = { calls += "toggle-insz" },
                    onKey = { inszKeys += it },
                    onSubmit = { calls += "submit-insz" },
                ),
            firstPin =
                FirstPinCallbacks(
                    onSubmit = { submitted += it },
                    describeError = { "Erreur" },
                    onDone = { calls += "first-pin-done" },
                    onCancel = { calls += "first-pin-cancel" },
                ),
            device =
                DeviceCallbacks(
                    onOpen = { calls += "open-${it.name.lowercase()}" },
                    onClose = { calls += "close-device" },
                    onRetry = { calls += "retry-device" },
                ),
        )

    private val base =
        LoginUiState(
            users = listOf(admin, cashier, waiterNoPin),
            shifts = listOf(shift(CASHIER_INSZ)),
            footer = "Chez Pili · T1",
            version = "1.2.3",
        )

    private fun show(
        state: LoginUiState,
        waitingOrders: Int = 0,
        answerBy: Instant? = null,
    ) {
        compose.setContent {
            PiliTheme(training = state.training) {
                ProvideUiText(AppLanguage.FR, catalog) {
                    LoginContent(state, callbacks, waitingOrders = waitingOrders, answerBy = answerBy)
                }
            }
        }
        compose.waitForIdle()
    }

    @Test
    fun aWaitingOnlineOrderAsksSomebodyToLogIn() {
        show(base, waitingOrders = 1, answerBy = Instant.parse("2026-10-09T10:33:00Z"))

        compose
            .onNodeWithTag("late_online_text")
            .assertTextEquals("Nouvelle commande en ligne à accepter avant 12:33. Connectez-vous pour répondre.")
        compose.onNodeWithTag("late_online_view").assertDoesNotExist()
        compose.onNodeWithTag("login_user_$CASHIER_INSZ").assertIsDisplayed()
    }

    @Test
    fun withoutAWaitingOrderTheLoginScreenHasNoStrip() {
        show(base)

        compose.onNodeWithTag("late_online_banner").assertDoesNotExist()
    }

    @Test
    fun theRootCarriesTheFeatureTagAndTheVersionIsShown() {
        show(base)

        compose.onNodeWithTag("placeholder_login").assertIsDisplayed()
        compose.onNodeWithTag("login_version").assertIsDisplayed().assertTextEquals("1.2.3")
        compose.onNodeWithTag("login_footer").assertTextEquals("Chez Pili · T1")
        compose.onNodeWithText("Qui êtes-vous ?").assertIsDisplayed()
    }

    @Test
    fun afterAnIdleLockTheScreenSaysWhyAboveTheTiles() {
        show(base.copy(idleLockedAfterMin = 5))

        compose.onNodeWithTag("idle_locked_notice").assertIsDisplayed()
            .assertTextEquals("Caisse verrouillée après 5 min d'inactivité")
        val notice = compose.onNodeWithTag("idle_locked_notice").getUnclippedBoundsInRoot()
        val firstTile = compose.onNodeWithText("Bob").getUnclippedBoundsInRoot()
        assertTrue("the line is above the tiles", notice.bottom <= firstTile.top)
    }

    @Test
    fun withoutAnIdleLockThereIsNoLine() {
        show(base)

        compose.onNodeWithTag("idle_locked_notice").assertDoesNotExist()
    }

    @Test
    fun noVersionLineWhenTheSettingsAreNotLoaded() {
        show(base.copy(version = ""))

        compose.onNodeWithTag("login_version").assertDoesNotExist()
    }

    @Test
    fun aTileShowsTheNameTheRoleAndTheShiftAndTapsThroughToTheCallback() {
        show(base)

        // 09:05 UTC is 11:05 in Brussels in October; the shift is not of today, so its date shows.
        compose.onNodeWithTag("login_user_$CASHIER_INSZ").assertTextContains("en service · le 09/10 à 11:05", substring = true)
        compose.onNodeWithTag("login_user_$CASHIER_INSZ").assertTextContains("Bob", substring = true).performClick()

        assertEquals(listOf(cashier), tapped)
    }

    @Test
    fun onlyThePeopleOnShiftAreShownWithAButtonForTheOthers() {
        show(base)

        compose.onNodeWithTag("login_user_$ADMIN_INSZ").assertDoesNotExist()
        compose.onNodeWithTag("login_user_$WAITER_INSZ").assertDoesNotExist()
        compose.onNodeWithTag("login_other").assertDoesNotExist()
        compose.onNodeWithTag("login_pick").assertTextEquals("Prendre mon service").performClick()
        assertEquals(listOf("pick-list"), calls)
    }

    @Test
    fun theListShowsTheOthersAndAWayBack() {
        show(base.copy(pickList = true))

        compose.onNodeWithTag("login_user_$CASHIER_INSZ").assertDoesNotExist()
        compose.onNodeWithTag("login_user_$ADMIN_INSZ").assertTextContains("Alice", substring = true)
            .assertTextContains("Gérant", substring = true)
        compose.onNodeWithTag("login_user_$WAITER_INSZ").assertTextContains("hors service", substring = true).performClick()
        compose.onNodeWithTag("login_pick").assertTextEquals("Retour")
        assertEquals(listOf(waiterNoPin), tapped)
    }

    @Test
    fun nobodyOnShiftIsSaidOnlyOnceTheShiftsAreRead() {
        show(base.copy(shifts = emptyList()))
        compose.onNodeWithTag("login_nobody").assertDoesNotExist()
    }

    @Test
    fun nobodyOnShiftIsSaid() {
        show(base.copy(shifts = emptyList(), shiftsLoaded = true))
        compose.onNodeWithTag("login_nobody").assertIsDisplayed()
        compose.onNodeWithTag("login_pick").assertIsDisplayed()
    }

    @Test
    fun theSelectedTileIsTheOneWithThePinPanel() {
        show(base.copy(pin = PinPanel(cashier)))

        compose.onNodeWithTag("login_pin_panel").assertIsDisplayed()
        compose.onNodeWithTag("login_pin_user").assertTextEquals("Bob")
        // Bob is on shift: the pad says which of the two actions it runs (UX audit L1).
        compose.onNodeWithTag("login_pin_title").assertTextEquals("Se connecter")
    }

    @Test
    fun thePinPadIsLaidOutLikeACalculator() {
        show(base.copy(pin = PinPanel(cashier)))

        compose.assertCalculatorLayout()
    }

    @Test
    fun theInszPadIsLaidOutLikeACalculator() {
        show(base.copy(numpadMode = true, insz = ""))

        compose.assertCalculatorLayout()
    }

    @Test
    fun thePinPadSendsItsKeysAndBackClosesIt() {
        show(base.copy(pin = PinPanel(cashier)))

        compose.onNodeWithTag("pin_pad").assertIsDisplayed()
        compose.onNodeWithTag("numpad_key_7").performClick()
        compose.onNodeWithTag("numpad_clear").performClick()
        compose.onNodeWithTag("numpad_back").performClick()
        compose.onNodeWithTag("pin_cancel").performClick()

        assertEquals(listOf(NumPadKey.Digit('7'), NumPadKey.Clear, NumPadKey.Backspace), pinKeys)
        assertEquals(listOf("pin-back"), calls)
    }

    @Test
    fun anOperatorOnShiftGetsTheTwoButtonsAndTheTitleSaysWhichRuns() {
        show(base.copy(pin = PinPanel(cashier)))

        compose.onNodeWithTag("login_mode_login").assertIsDisplayed().assertTextEquals("Se connecter")
        compose.onNodeWithTag("login_end_shift").assertIsDisplayed().assertTextEquals("Terminer le service")
        compose.onNodeWithTag("login_pin_title").assertTextEquals("Se connecter")
        compose.onNodeWithTag("login_end_shift").performClick()
        compose.onNodeWithTag("login_mode_login").performClick()
        assertEquals(listOf("shift-mode-true", "shift-mode-false"), calls)
    }

    @Test
    fun theTwoButtonsAreAtLeast48dpHigh() {
        show(base.copy(pin = PinPanel(cashier)))

        for (tag in listOf("login_mode_login", "login_end_shift")) {
            assertTrue(compose.onNodeWithTag(tag).getUnclippedBoundsInRoot().height >= 48.dp)
        }
    }

    @Test
    fun theChosenButtonIsTheSelectedOne() {
        show(base.copy(pin = PinPanel(cashier, endShift = true)))

        compose.onNodeWithTag("login_end_shift").assert(SemanticsMatcher.expectValue(SemanticsProperties.Selected, true))
        compose.onNodeWithTag("login_mode_login").assert(SemanticsMatcher.expectValue(SemanticsProperties.Selected, false))
    }

    @Test
    fun anOperatorOffShiftKeepsTheUsualPinTitleAndNoChoice() {
        show(base.copy(pin = PinPanel(admin)))

        compose.onNodeWithTag("login_pin_title").assertTextEquals("Code PIN")
        compose.onNodeWithTag("login_mode_login").assertDoesNotExist()
    }

    @Test
    fun theLoginScreenOffersNoLanguage() {
        show(base.copy(pin = PinPanel(admin)))

        listOf("fr", "en", "zh").forEach {
            compose.onNodeWithTag("login_user_lang_$it").assertDoesNotExist()
            compose.onNodeWithTag("login_language_$it").assertDoesNotExist()
        }
    }

    @Test
    fun noEndShiftToggleForAnOperatorOffShift() {
        show(base.copy(pin = PinPanel(admin)))

        compose.onNodeWithTag("login_end_shift").assertDoesNotExist()
    }

    @Test
    fun theEndShiftModeChangesTheTitleAndTheHint() {
        show(base.copy(pin = PinPanel(cashier, endShift = true)))

        compose.onNodeWithTag("login_pin_title").assertTextEquals("Fin de service")
        compose.onNodeWithText("le code PIN termine le service").assertIsDisplayed()
    }

    // ── The badge hints (lane 5) ──────────────────────────────────

    @Test
    fun theTilesHintAtTheBadgeOnlyWithBadgeLoginAndNotInInszMode() {
        show(base.copy(badgeReaderOn = true, badgeLoginOn = true))
        compose.onNodeWithTag("login_badge_hint").assertIsDisplayed().assertTextEquals(catalog.text("login_badge_hint", AppLanguage.FR))
    }

    @Test
    fun noBadgeHintInInszMode() {
        show(base.copy(badgeReaderOn = true, badgeLoginOn = true, numpadMode = true))
        compose.onNodeWithTag("login_badge_hint").assertDoesNotExist()
    }

    @Test
    fun noBadgeHintWithoutBadgeLogin() {
        show(base.copy(badgeReaderOn = true, badgeLoginOn = false))
        compose.onNodeWithTag("login_badge_hint").assertDoesNotExist()
    }

    @Test
    fun thePinPadHintsAtTheBadgeInEndShiftModeWithAReader() {
        show(base.copy(badgeReaderOn = true, pin = PinPanel(cashier, endShift = true)))
        compose
            .onNodeWithTag("login_end_shift_badge_hint")
            .assertIsDisplayed()
            .assertTextEquals(catalog.text("end_shift_badge_hint", AppLanguage.FR))
    }

    @Test
    fun noEndShiftBadgeHintOutsideEndShiftMode() {
        show(base.copy(badgeReaderOn = true, pin = PinPanel(cashier, endShift = false)))
        compose.onNodeWithTag("login_end_shift_badge_hint").assertDoesNotExist()
    }

    @Test
    fun noEndShiftBadgeHintWithTheReaderOff() {
        show(base.copy(badgeReaderOn = false, pin = PinPanel(cashier, endShift = true)))
        compose.onNodeWithTag("login_end_shift_badge_hint").assertDoesNotExist()
    }

    @Test
    fun anOperatorWithoutAPinOnShiftGetsLoginBackAndEndShift() {
        show(base.copy(shifts = listOf(shift(WAITER_INSZ)), pin = PinPanel(waiterNoPin, error = "PIN incorrect")))

        compose.onNodeWithTag("pin_pad").assertDoesNotExist()
        compose.onNodeWithTag("login_pin_error").assertTextContains("PIN incorrect")
        compose.onNodeWithTag("login_pin_login").assertTextEquals("Se connecter")
        compose.onNodeWithTag("login_end_shift").assertTextEquals("Terminer le service")
        compose.onNodeWithTag("login_pin_login").performClick()
        compose.onNodeWithTag("login_pin_back").performClick()
        compose.onNodeWithTag("login_end_shift").performClick()

        assertEquals(listOf("pin-login", "pin-back", "end-shift"), calls)
    }

    @Test
    fun anOperatorWithoutAPinOffShiftHasNoEndShiftButton() {
        show(base.copy(pin = PinPanel(waiterNoPin)))

        compose.onNodeWithTag("login_pin_login").assertIsDisplayed()
        compose.onNodeWithTag("login_end_shift").assertDoesNotExist()
    }

    @Test
    fun theInszEntryHasElevenBoxesAndALoginButtonEnabledOnlyWhenComplete() {
        show(base.copy(numpadMode = true, insz = "8501010012"))

        compose.onNodeWithTag("login_numpad").assertIsDisplayed()
        compose.onNodeWithTag("login_insz_digit_9").onChild().assertTextEquals("2")
        compose.onNodeWithTag("login_insz_digit_10").onChild().assertTextEquals("")
        compose.onNodeWithTag("login_insz_submit").assertIsNotEnabled()
        compose.onNodeWithTag("login_user_$ADMIN_INSZ").assertDoesNotExist()
    }

    @Test
    fun aCompleteInszCanBeSubmittedAndTheKeysAreForwarded() {
        show(base.copy(numpadMode = true, insz = "85010100123"))

        compose.onNodeWithTag("numpad_key_5").performClick()
        compose.onNodeWithTag("login_insz_submit").assertIsEnabled().performClick()

        assertEquals(listOf(NumPadKey.Digit('5')), inszKeys)
        assertEquals(listOf("submit-insz"), calls)
    }

    @Test
    fun theOtherPersonButtonIsUnderTheListOfTheOthers() {
        show(base.copy(pickList = true))
        compose.onNodeWithTag("login_other").assertTextEquals("Autre personne (INSZ)").performClick()
        assertEquals(listOf("toggle-insz"), calls)
    }

    @Test
    fun theBackButtonLeavesTheInszEntry() {
        show(base.copy(numpadMode = true))
        compose.onNodeWithTag("login_other").assertTextEquals("Retour")
    }

    @Test
    fun withoutUsersThereIsNoOtherPersonButton() {
        show(base.copy(users = emptyList(), numpadMode = true))

        compose.onNodeWithTag("login_other").assertDoesNotExist()
        compose.onNodeWithTag("login_numpad").assertIsDisplayed()
    }

    @Test
    fun theChecksPanelListsEachDeviceWithItsAnswer() {
        val checks =
            listOf(
                StartupCheck(CheckId.Fdm, CheckState.Ok, "check_connected"),
                StartupCheck(CheckId.Ticket, CheckState.Err, "check_unreachable"),
                StartupCheck(CheckId.Kitchen, CheckState.None, "check_not_configured"),
                StartupCheck(CheckId.Hubrise, CheckState.Warn, "check_not_connected"),
            )
        show(base.copy(checks = checks))

        compose.onNodeWithTag("login_checks").assertIsDisplayed()
        compose.onNodeWithTag("login_check_text_fdm").assertTextEquals("connecté")
        compose.onNodeWithTag("login_check_text_ticket").assertTextEquals("injoignable")
        compose.onNodeWithTag("login_check_text_kitchen").assertTextEquals("non configuré")
        compose.onNodeWithTag("login_check_text_hubrise").assertTextEquals("non connecté")
        compose.onNodeWithText("FDM").assertIsDisplayed()
        compose.onNodeWithText("Commandes en ligne").assertIsDisplayed()
        compose.onNodeWithText("Imprimante ticket").assertIsDisplayed()
    }

    @Test
    fun theTerminalLineSaysWhyItDoesNotAnswer() {
        val checks =
            listOf(
                StartupCheck(CheckId.Fdm, CheckState.Ok, "check_connected"),
                StartupCheck(CheckId.Terminal, CheckState.Err, "check_unreachable", "connection refused"),
            )
        show(base.copy(checks = checks))

        compose.onNodeWithText("Terminal de paiement").assertIsDisplayed()
        compose.onNodeWithTag("login_check_text_terminal").assertTextEquals("injoignable")
        compose.onNodeWithTag("login_check_terminal").assert(
            SemanticsMatcher.expectValue(SemanticsProperties.ContentDescription, listOf("connection refused")),
        )
    }

    @Test
    fun anErrorLineIsShownUnderTheTitle() {
        show(base.copy(error = "PIN requis"))

        compose.onNodeWithTag("login_error").assertTextEquals("PIN requis")
    }

    @Test
    fun theTrainingBannerShowsOnlyInTrainingMode() {
        show(base)
        compose.onNodeWithTag("training_banner").assertDoesNotExist()
    }

    @Test
    fun theTrainingBannerIsShownInTrainingMode() {
        show(base.copy(training = true))
        compose.onNodeWithTag("training_banner").assertIsDisplayed()
    }

    @Test
    fun theFirstPinDialogAsksForThePinTwiceAndSubmitsItOnce() {
        show(base.copy(firstPin = FirstPinTarget(ADMIN_INSZ, "Alice")))

        compose.onNodeWithTag("pili_dialog").assertIsDisplayed()
        compose.onAllNodesWithText("Choisissez votre PIN")[0].assertExists()
        "43214321".forEach { compose.onNodeWithTag("numpad_key_$it").performClick() }
        compose.waitForIdle()

        assertEquals(listOf("4321"), submitted)
        assertEquals(listOf("first-pin-done"), calls)
    }

    @Test
    fun cancellingTheFirstPinDialogCallsBack() {
        show(base.copy(firstPin = FirstPinTarget(ADMIN_INSZ, "Alice")))

        compose.onNodeWithTag("pin_cancel").performClick()

        assertEquals(listOf("first-pin-cancel"), calls)
    }

    // ── Status sheet (L2) ─────────────────────────────────────────

    private val ticketDown =
        base.copy(
            checks =
                listOf(
                    StartupCheck(CheckId.Fdm, CheckState.Ok, "check_connected"),
                    StartupCheck(CheckId.Ticket, CheckState.Err, "check_unreachable"),
                ),
            checkedAt = mapOf(CheckId.Ticket to java.time.Instant.parse("2026-10-09T10:05:09Z")),
        )

    @Test
    fun aCheckRowIsAButtonOf48DpAndTapsOpenItsSheet() {
        show(ticketDown)

        val bounds = compose.onNodeWithTag("login_check_ticket").getUnclippedBoundsInRoot()
        assertTrue(bounds.height >= 48.dp)
        compose.onNodeWithTag("login_check_ticket").assertHasClickAction()
        compose.onNodeWithTag("login_check_ticket").performClick()
        assertEquals(listOf("open-ticket"), calls)
    }

    @Test
    fun theRowIsDescribedLikeTheAriaLabelOfTheVueRow() {
        show(ticketDown)

        compose.onNodeWithTag("login_check_ticket").assert(
            SemanticsMatcher.expectValue(SemanticsProperties.ContentDescription, listOf("Imprimante ticket : Ne répond pas")),
        )
    }

    @Test
    fun theSheetShowsTheDeviceTheStateTheReasonAndTheTimeOfTheLastCheck() {
        show(ticketDown.copy(deviceSheet = CheckId.Ticket))

        // The device name is on its row and again as the title of the sheet.
        compose.onAllNodesWithText("Imprimante ticket").assertCountEquals(2)
        compose.onNodeWithTag("device_sheet_state").assertTextEquals("Ne répond pas")
        compose.onNodeWithTag("device_sheet_reason").assertTextContains("ne répond pas", substring = true)
        // 10:05:09 UTC is 12:05:09 in Belgium (summer time).
        compose.onNodeWithTag("device_sheet_checked").assertTextEquals("Dernière vérification : 12:05:09")
    }

    @Test
    fun retryAndCloseCallTheirCallbacksAndRetryWaitsWhileBusy() {
        show(ticketDown.copy(deviceSheet = CheckId.Ticket))
        compose.onNodeWithTag("device_sheet_retry").assertIsEnabled().performClick()
        compose.onNodeWithTag("device_sheet_close").performClick()
        assertEquals(listOf("retry-device", "close-device"), calls)
    }

    @Test
    fun theRetryButtonWaitsWhileTheCheckRuns() {
        show(ticketDown.copy(deviceSheet = CheckId.Ticket, deviceBusy = true))
        compose.onNodeWithTag("device_sheet_retry").assertIsNotEnabled()
    }

    @Test
    fun theTerminalSheetGivesTheReasonOfTheEngine() {
        val state =
            base.copy(
                checks = listOf(StartupCheck(CheckId.Terminal, CheckState.Err, "check_unreachable", "connection refused")),
                deviceSheet = CheckId.Terminal,
            )
        show(state)

        compose.onNodeWithTag("device_sheet_reason").assertTextEquals("injoignable: connection refused")
        compose.onNodeWithTag("device_sheet_checked").assertTextEquals("Pas encore vérifié")
    }
}
