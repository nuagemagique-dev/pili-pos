package dev.nuagemagique.pilipos.feature.settings

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import dev.nuagemagique.pilipos.feature.settings.alerts.OwnerAlertsCallbacks
import dev.nuagemagique.pilipos.feature.settings.alerts.OwnerAlertsSection
import dev.nuagemagique.pilipos.feature.settings.alerts.OwnerAlertsUiState
import dev.nuagemagique.pilipos.feature.settings.alerts.ownerAlerts
import dev.nuagemagique.pilipos.feature.settings.alerts.toDraft
import dev.nuagemagique.pilipos.feature.settings.favourites.FavouritesCallbacks
import dev.nuagemagique.pilipos.feature.settings.favourites.FavouritesSection
import dev.nuagemagique.pilipos.feature.settings.favourites.FavouritesUiState
import dev.nuagemagique.pilipos.feature.settings.fdmtoken.FdmTokenCallbacks
import dev.nuagemagique.pilipos.feature.settings.fdmtoken.FdmTokenSection
import dev.nuagemagique.pilipos.feature.settings.fdmtoken.FdmTokenUiState
import dev.nuagemagique.pilipos.feature.settings.forgotten.ForgottenShiftsSection
import dev.nuagemagique.pilipos.feature.settings.forgotten.ForgottenShiftsUiState
import dev.nuagemagique.pilipos.feature.settings.quicknotes.QuickNotesCallbacks
import dev.nuagemagique.pilipos.feature.settings.quicknotes.QuickNotesSection
import dev.nuagemagique.pilipos.feature.settings.quicknotes.QuickNotesUiState
import dev.nuagemagique.pilipos.feature.settings.slipprinters.SlipPrintersCallbacks
import dev.nuagemagique.pilipos.feature.settings.slipprinters.SlipPrintersSection
import dev.nuagemagique.pilipos.feature.settings.slipprinters.SlipPrintersUiState
import dev.nuagemagique.pilipos.feature.settings.staffswitch.StaffSwitchSection
import dev.nuagemagique.pilipos.feature.settings.staffswitch.StaffSwitchUiState
import dev.nuagemagique.pilipos.feature.settings.vouchers.GiftVoucherCallbacks
import dev.nuagemagique.pilipos.feature.settings.vouchers.GiftVoucherSection
import dev.nuagemagique.pilipos.feature.settings.vouchers.GiftVoucherUiState
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import dev.nuagemagique.pilipos.ui.text.ProvideUiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.pos_ffi.GiftVoucherSettings

/**
 * The alerts, gift voucher, quick notes and FDM token panels of the settings screen are drawn for a manager only, in the wide
 * and in the narrow layout (`SettingsView.vue`: `v-if="auth.isManager"`).
 */
@RunWith(RobolectricTestRunner::class)
internal abstract class ManagerPanelsRules {
    @get:Rule
    val compose = createComposeRule()

    private val catalog = I18nTestSupport.catalog()

    private val alerts =
        ownerAlerts().let { OwnerAlertsUiState(manager = true, settings = it, draft = it.toDraft()) }
    private val vouchers =
        GiftVoucherSettings(enabled = false, validityMonths = 12, maxAmountCents = 50_000L).let {
            GiftVoucherUiState(manager = true, stored = it, enabled = it.enabled, validity = "${it.validityMonths}")
        }

    private val quickNotes =
        QuickNotesUiState(manager = true, stored = listOf("Sans wasabi"), notes = listOf("Sans wasabi"))

    private val noop =
        SettingsCallbacks(
            onToggleTraining = {},
            onLanguage = {},
            onProductLabel = {},
            onTablePlanInput = {},
            onSaveTablePlan = {},
            onRow = {},
            onNewName = {},
            onNewInsz = {},
            onNewRole = {},
            onAddEmployee = {},
            onPin = {},
            onDeactivate = {},
            onToggleHubrise = {},
            onReloadDeliveries = {},
        )

    private fun show(state: SettingsUiState) {
        compose.setContent {
            PiliTheme {
                ProvideUiText(AppLanguage.FR, catalog) {
                    SettingsContent(
                        state,
                        noop,
                        slots =
                            SettingsSlots(
                                alerts = { OwnerAlertsSection(alerts, OwnerAlertsCallbacks()) },
                                vouchers = { GiftVoucherSection(vouchers, GiftVoucherCallbacks({}, {}, {}, {})) },
                                quickNotes = { QuickNotesSection(quickNotes, QuickNotesCallbacks()) },
                                fdmToken = { FdmTokenSection(FdmTokenUiState(), FdmTokenCallbacks()) },
                                favourites = { FavouritesSection(FavouritesUiState(), FavouritesCallbacks()) },
                                slipPrinters = { SlipPrintersSection(SlipPrintersUiState(), SlipPrintersCallbacks()) },
                                forgottenShifts = { ForgottenShiftsSection(ForgottenShiftsUiState(emptyList()), onEdit = {}) },
                                lesson = { LessonPanel(running = false, onStart = {}) },
                                staffSwitch = { StaffSwitchSection(StaffSwitchUiState(), onEnabled = {}) },
                            ),
                    )
                }
            }
        }
        compose.waitForIdle()
    }

    private val panels =
        mapOf(
            SettingsGroup.TEAM to listOf("settings_lesson", "staff_switch_section", "forgotten_shifts_section"),
            SettingsGroup.MENU to listOf("gv_settings", "quick_notes_section", "favourites_section"),
            SettingsGroup.DEVICES to listOf("fdm_token_section", "slip_printers_section"),
            SettingsGroup.ADVANCED to listOf("alerts_section"),
        )

    /** Shows [group]: a tap in the wide layout, nothing in the narrow one, which stacks every panel. */
    protected abstract fun open(group: SettingsGroup)

    @Test
    fun aNonManagerGetsNoneOfThePanels() {
        show(workerState())

        panels.forEach { (group, tags) ->
            open(group)
            tags.forEach { compose.onNodeWithTag(it).assertDoesNotExist() }
        }
        compose.onNodeWithTag("settings_rows").assertIsDisplayed()
    }

    @Test
    fun aManagerGetsAllOfThem() {
        show(managerState())

        panels.forEach { (group, tags) ->
            open(group)
            tags.forEach { compose.onNodeWithTag(it).performScrollTo().assertIsDisplayed() }
        }
    }

    protected fun left(tag: String): Float = compose.onNodeWithTag(tag).fetchSemanticsNode().positionInRoot.x

    protected fun showManager() = show(managerState())
}

@Config(qualifiers = "w1920dp-h1080dp-mdpi")
internal class SettingsManagerPanelsWideTest : ManagerPanelsRules() {
    override fun open(group: SettingsGroup) {
        compose.onNodeWithTag("settings_group_" + group.key).performClick()
    }

    @Test
    fun theEmployeesStayBesideThePanelsInTheirOwnColumn() {
        showManager()

        compose.onNodeWithTag("settings_workers").assertIsDisplayed()
        compose.onNodeWithTag("staff_switch_section").assertIsDisplayed()
        assertTrue(left("settings_workers") < left("staff_switch_section"))
    }
}

@Config(qualifiers = "w800dp-h1280dp-mdpi")
internal class SettingsManagerPanelsNarrowTest : ManagerPanelsRules() {
    override fun open(group: SettingsGroup) = Unit
}
