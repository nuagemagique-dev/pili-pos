package dev.nuagemagique.pilipos.feature.login

import dev.nuagemagique.pilipos.ui.components.PinMode
import dev.nuagemagique.pilipos.ui.components.PinPadState
import uniffi.pos_ffi.OpenShift
import uniffi.pos_ffi.User
import java.time.Instant

/** Result of one start-up check, the `state` of a `Check` in `LoginView.vue`. */
internal enum class CheckState {
    /** Working. */
    Ok,

    /** Reachable with a warning, or configured but not reachable. */
    Warn,

    /** Not working. */
    Err,

    /** Not configured, or the engine did not answer. */
    None,
}

/** The device a start-up check is about, in the order the Vue screen lists them. */
internal enum class CheckId(
    /** Vue key of the label, or null when the label is a fixed name (FDM, HubRise). */
    val labelKey: String?,
) {
    Fdm(null),
    Ticket("check_ticket_printer"),
    Kitchen("check_kitchen_printer"),
    Terminal("check_payment_terminal"),
    Hubrise(null),
    // No e-mail line since 2026-12-18 (Bruno): the digital ticket reports its own outcome at the sale.
}

/**
 * One line of the checks panel: the device, its [state] and the Vue key of the [textKey] shown on the right. [detail]
 * is why a device does not answer (the tooltip of the Vue row), when the engine said.
 */
internal data class StartupCheck(
    val id: CheckId,
    val state: CheckState,
    val textKey: String,
    val detail: String? = null,
)

/**
 * The PIN panel next to the tiles (`pinMode` of `LoginView.vue`).
 *
 * [pad] collects the 4 digits of an operator who has a PIN. [endShift] true makes the PIN end the shift instead
 * of opening the session. [error] is the refusal of an action that has no pad (an operator without a PIN).
 */
internal data class PinPanel(
    val user: User,
    val endShift: Boolean = false,
    val pad: PinPadState = PinPadState(PinMode.Verify),
    val error: String? = null,
)

/** The manager who must choose a first PIN (`firstPinUser` of `LoginView.vue`). */
internal data class FirstPinTarget(
    val insz: String,
    val name: String,
)

/** Everything the login screen draws. */
internal data class LoginUiState(
    /** The active users, one tile each. */
    val users: List<User> = emptyList(),
    /** The open shifts: who is clocked in since when. */
    val shifts: List<OpenShift> = emptyList(),
    /** False until the open shifts were read once: until then the screen does not say that nobody is on shift. */
    val shiftsLoaded: Boolean = false,
    /** True while the list of the people who are not on shift replaces the tiles of those who are. */
    val pickList: Boolean = false,
    /** True when the INSZ entry replaces the tiles (no user, the list failed, or the operator asked for it). */
    val numpadMode: Boolean = false,
    /** The INSZ typed so far, at most [INSZ_LENGTH] digits. */
    val insz: String = "",
    /** The refusal shown under the title. */
    val error: String? = null,
    /** The PIN panel, or null. */
    val pin: PinPanel? = null,
    /** The first-PIN dialog, or null. */
    val firstPin: FirstPinTarget? = null,
    /** The start-up checks; empty until they all ran. */
    val checks: List<StartupCheck> = emptyList(),
    /** When each check last ran, for the status sheet. */
    val checkedAt: Map<CheckId, Instant> = emptyMap(),
    /** The FDM code of the last FDM reading, the reason shown by the FDM sheet. */
    val fdmCode: String? = null,
    /** The device whose status sheet is open (UX audit L2), or null. */
    val deviceSheet: CheckId? = null,
    /** True while "Réessayer maintenant" of the status sheet runs. */
    val deviceBusy: Boolean = false,
    /** Restaurant name and terminal id. */
    val footer: String = "",
    /** The version number of the software (art. 47), such as `1.0.3`; empty when the settings are not loaded. */
    val version: String = "",
    /** True while the till is in training mode. */
    val training: Boolean = false,
    /** True when a badge reader is chosen (the end-of-shift pad invites to present the badge). */
    val badgeReaderOn: Boolean = false,
    /** Minutes of inactivity after which the engine locked the till (UX audit L4), until someone logs in; or null. */
    val idleLockedAfterMin: Int? = null,
    /** True when the reader is on and a badge logs the cashiers and waiters in (the tiles invite to present it). */
    val badgeLoginOn: Boolean = false,
) {
    /** When the open shift of [insz] started, or null when that operator is off shift. */
    fun shiftStart(insz: String): String? = shifts.firstOrNull { it.userInsz == insz }?.startedAt

    /** The tiles shown now: the people on shift, or in the [pickList] everyone else. */
    val shownUsers: List<User> get() = users.filter { (shiftStart(it.insz) == null) == pickList }

    /** The name of the known user [insz], or the INSZ itself. */
    fun nameOf(insz: String): String = users.firstOrNull { it.insz == insz }?.name ?: insz

    companion object {
        /** An INSZ has 11 digits. */
        const val INSZ_LENGTH: Int = 11
    }
}

/** One-shot effects of the login screen, each delivered once and only after a user action. */
internal sealed interface LoginEffect {
    /** A session was opened: show the Tables screen (PD211). */
    data object GoToTables : LoginEffect

    /** The same operator is back after an idle lock and their order is still open: show it again (UX audit T6). */
    data class GoToOrder(
        val orderId: Long,
    ) : LoginEffect
}
