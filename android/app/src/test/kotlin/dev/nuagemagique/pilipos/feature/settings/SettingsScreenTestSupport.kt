@file:Suppress("MatchingDeclarationName")

package dev.nuagemagique.pilipos.feature.settings

import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.nav.AppNavigator
import dev.nuagemagique.pilipos.nav.SettingsEntry
import dev.nuagemagique.pilipos.ui.badge.badgeView
import uniffi.pos_ffi.ActiveBadge
import uniffi.pos_ffi.BadgeLogEntry
import uniffi.pos_ffi.BadgeOverview
import uniffi.pos_ffi.OnlineOrdersStatus
import uniffi.pos_ffi.SwitchChange

/** An [AppNavigator] that records what it was asked. */
internal class RecordingNavigator : AppNavigator {
    val calls: MutableList<String> = mutableListOf()

    override fun navigate(route: String) {
        calls += "navigate:$route"
    }

    override fun back() {
        calls += "back"
    }

    override fun toLogin() {
        calls += "toLogin"
    }

    override fun replaceAll(route: String) {
        calls += "replaceAll:$route"
    }
}

/** Real string ids for the rows of a render test (the rows of [testRegistry] carry placeholder ids). */
internal val shownOpen = SettingsEntry("a.open", R.string.ui_settings_service_title, "settings-open", 10, managerOnly = false)
internal val shownAbout = SettingsEntry("platform.about", R.string.ui_tables_signed_out, "settings-about", 900, managerOnly = true)
internal val shownExport = SettingsEntry("platform.export", R.string.ui_settings_rows_title, "settings-export", 910, managerOnly = true)

/** The state of a manager's screen: three employees, two deliveries, the mail service up. */
internal fun managerState(
    rows: List<SettingsEntry> = listOf(shownOpen, shownAbout, shownExport),
    hubrise: HubriseSwitchState = HubriseSwitchState(),
    badge: BadgePanelState = badgePanel(reader = "off", open = false),
): SettingsUiState =
    SettingsUiState(
        rows = rows,
        isManager = true,
        currentInsz = ADMIN_INSZ,
        info = engineSettings(),
        users = listOf(admin, cashier, waiter),
        fdmConnected = true,
        deliveries = listOf(delivery(1L), delivery(2L).copy(status = "failed", attempts = 3L, lastError = "smtp 550")),
        mailStatus = mail(),
        hubrise = hubrise,
        badge = badge,
    )

/** The state of a non-manager's screen: only the rows open to every role. */
internal fun workerState(rows: List<SettingsEntry> = listOf(shownOpen)): SettingsUiState =
    SettingsUiState(rows = rows, isManager = false, currentInsz = CASHIER_INSZ, info = engineSettings())

internal fun switchChange(
    enabled: Boolean,
    source: String = "admin",
    by: String? = "Alice",
    at: String = "2026-10-09 09:05:00",
): SwitchChange = SwitchChange(enabled = enabled, source = source, changedBy = by, changedAt = at)

internal fun hubriseOn(
    open: Long = 0L,
    log: List<SwitchChange> = emptyList(),
): HubriseSwitchState = HubriseSwitchState(enabled = true, visible = true, onlineOrdersOpen = open, log = log)

/** A set-up online orders panel for a manager, with two channels, a pull at 10:00 UTC and no export yet. */
internal fun connectedState(
    manager: Boolean = true,
    status: OnlineOrdersStatus = onlineStatus(),
): HubriseUiState =
    HubriseUiState(
        active = true,
        isManager = manager,
        status = status,
        channels = listOf(channel("Deliveroo"), channel("Webshop", ChannelKind.WEBSHOP, ChannelPayment.ONLINE, ChargePolicy.INCLUDE)),
    )

/** Bob (the cashier) holds a badge linked on 17 October by Alice. */
internal val bobBadge = ActiveBadge(CASHIER_INSZ, "Bob", "2026-10-17 10:00:00", ADMIN_INSZ, "Alice")

internal val badgeLog =
    listOf(
        BadgeLogEntry("link", CASHIER_INSZ, "Bob", ADMIN_INSZ, "Alice", "2026-10-17 10:00:00", null),
        BadgeLogEntry("settings", null, null, ADMIN_INSZ, "Alice", "2026-10-17 09:58:00", "{}"),
    )

/** The badge panel of a manager: the reader [reader], Bob holding a badge, two log rows. */
@Suppress("LongParameterList")
internal fun badgePanel(
    reader: String = "usb",
    login: Boolean = false,
    open: Boolean = true,
    hasNfc: Boolean = false,
    nfcEnabled: Boolean = true,
    relink: Boolean = false,
    typed: BadgeTimingDraft? = null,
    editing: TimingField? = null,
    error: String? = null,
): BadgePanelState =
    BadgePanelState(
        open = open,
        settings = badgeView(reader = reader, loginEnabled = login, relink = relink),
        overview = BadgeOverview(listOf(bobBadge), badgeLog),
        typed = typed,
        editing = editing,
        error = error,
        hasNfc = hasNfc,
        nfcEnabled = nfcEnabled,
    )
