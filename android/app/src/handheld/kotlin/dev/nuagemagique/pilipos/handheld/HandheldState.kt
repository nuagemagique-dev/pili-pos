package dev.nuagemagique.pilipos.handheld

import androidx.annotation.StringRes
import dev.nuagemagique.pilipos.R
import uniffi.pos_ffi.HandheldPayment
import uniffi.pos_ffi.HandheldStatus
import uniffi.pos_ffi.PairedDevice
import uniffi.pos_ffi.PosException
import java.time.Instant

/** The most handhelds a till takes, and the longest name the keyboard lets a manager type. */
internal const val HANDHELD_MAX_DEVICES = 5
internal const val HANDHELD_NAME_MAX = 24

/** The payment providers, by the names the engine uses. */
internal const val PROVIDER_NONE = "none"
internal const val PROVIDER_SIMULATOR = "simulator"
internal const val PROVIDER_WORLDLINE = "worldline_tap"

/** A device seen less than this long ago shows as connected. */
private const val ONLINE_SECONDS = 60L

/** The part of the page a refusal belongs to: its text shows there. */
internal enum class HandheldPanel { Switch, Provider, Devices }

/** A question the page asks before it acts. */
internal sealed interface HandheldQuestion {
    /** Switch every handheld off. */
    data object SwitchOff : HandheldQuestion

    /** Revoke [device]. */
    data class Revoke(
        val device: PairedDevice,
    ) : HandheldQuestion
}

/** Where the manager is in linking a handheld. */
internal sealed interface HandheldPairing {
    /** The name is being typed. */
    data object Naming : HandheldPairing

    /** The engine is making the code of [name]. */
    data class Preparing(
        val name: String,
    ) : HandheldPairing

    /** The code is on screen until [expiresAt]; null [matrix] once expired. */
    data class Showing(
        val name: String,
        val matrix: List<List<Boolean>>?,
        val expiresAt: Instant,
        val secondsLeft: Long,
    ) : HandheldPairing {
        val expired: Boolean get() = secondsLeft <= 0L
    }
}

/** The payment of [table] was settled: [text] says what follows. */
internal data class HandheldResolved(
    @StringRes val text: Int,
    val table: String,
)

/** What the waiter handhelds page shows. */
internal data class HandheldUiState(
    val manager: Boolean = false,
    /** Null until the first answer. */
    val status: HandheldStatus? = null,
    /** Why there is no [status]. */
    val loadError: String? = null,
    /** A change is under way: the buttons wait. */
    val busy: Boolean = false,
    val refusal: Pair<HandheldPanel, String>? = null,
    /** Worldline was picked, the trial is not accepted yet. */
    val worldlineProposed: Boolean = false,
    val question: HandheldQuestion? = null,
    val pairing: HandheldPairing? = null,
    /** The name of the handheld that was just linked. */
    val linked: String? = null,
    val showRevoked: Boolean = false,
    /** The payments a person has to look at. */
    val payments: List<HandheldPayment> = emptyList(),
    val resolving: HandheldResolving? = null,
    /** What became of the payment that was just settled. */
    val resolved: HandheldResolved? = null,
    val now: Instant = Instant.EPOCH,
) {
    val live: List<PairedDevice> get() = status?.devices.orEmpty().filter { !it.revoked }
    val revoked: List<PairedDevice> get() = status?.devices.orEmpty().filter { it.revoked }
    val full: Boolean get() = live.size >= HANDHELD_MAX_DEVICES

    /** The code holds the address of the till, so there is none without a network. */
    val canPair: Boolean get() = status?.enabled == true && status.listening != null && !full && !busy

    /** The provider button that is marked. */
    val provider: String get() = if (worldlineProposed) PROVIDER_WORLDLINE else status?.provider ?: PROVIDER_NONE

    /** Worldline is picked and the trial still has to be accepted. */
    val mustAccept: Boolean get() = provider == PROVIDER_WORLDLINE && (worldlineProposed || status?.acceptUnvalidated != true)

    /** The text of the refusal shown in [panel]. */
    fun refusalOf(panel: HandheldPanel): String? = refusal?.takeIf { it.first == panel }?.second
}

/** What a manager can do on the page. */
internal data class HandheldCallbacks(
    val onBack: () -> Unit = {},
    val onRetry: () -> Unit = {},
    val onSwitch: () -> Unit = {},
    val onProvider: (String) -> Unit = {},
    val onAcceptTrial: () -> Unit = {},
    val onPair: () -> Unit = {},
    val onName: (String) -> Unit = {},
    val onNewCode: () -> Unit = {},
    val onCancelPairing: () -> Unit = {},
    val onRevoke: (PairedDevice) -> Unit = {},
    val onShowRevoked: () -> Unit = {},
    val onAnswer: (Boolean) -> Unit = {},
    /** The next step of settling a payment, null to give up. */
    val onResolving: (HandheldResolving?) -> Unit = {},
    /** The PIN that confirms it; throws the refusal. */
    val onPin: suspend (String) -> Unit = {},
    val describeRefusal: (Throwable) -> String = { "" },
    val onResolved: () -> Unit = {},
)

/** True when a device last seen at [seen] counts as connected at [now]. */
internal fun isOnline(
    seen: Instant?,
    now: Instant,
): Boolean = seen != null && now.epochSecond - seen.epochSecond < ONLINE_SECONDS

/** `4:07` for 247 seconds. */
internal fun countdown(seconds: Long): String = "%d:%02d".format(seconds / SECONDS_PER_MINUTE, seconds % SECONDS_PER_MINUTE)

private const val SECONDS_PER_MINUTE = 60L

/**
 * The code of a refusal of the handheld administration, or null. These codes are not in the engine's own list, so
 * they may come as a coded refusal or as the bare text of an internal one.
 */
internal fun handheldCode(error: Throwable): String? =
    when (error) {
        is PosException.Coded -> error.code
        is PosException.Internal -> error.detail.substringBefore('|').trim()
        else -> null
    }

/** The text of a refusal [code] of the handheld administration; null for a code the page does not know. */
@StringRes
internal fun handheldRefusalText(code: String?): Int? =
    when (code) {
        "handheld_payment_open" -> R.string.hht_off_refused_payment
        "handheld_sign_pending" -> R.string.hht_off_refused_fdm
        "handheld_disabled" -> R.string.hht_err_handheld_disabled
        "handheld_name_invalid" -> R.string.hht_err_handheld_name_invalid
        "handheld_provider_invalid" -> R.string.hht_err_handheld_provider_invalid
        "too_many_devices" -> R.string.hht_pair_limit
        "softpos_unvalidated" -> R.string.hht_unvalidated_title
        "handheld_ticket_claimed" -> R.string.hht_err_handheld_ticket_claimed
        else -> null
    }
