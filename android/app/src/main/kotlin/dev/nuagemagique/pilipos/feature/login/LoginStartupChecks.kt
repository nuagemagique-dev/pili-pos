package dev.nuagemagique.pilipos.feature.login

import dev.nuagemagique.pilipos.engine.EngineGateway
import dev.nuagemagique.pilipos.ui.fdm.FdmStore
import dev.nuagemagique.pilipos.ui.scaffold.ticketPrinterAnswer
import kotlinx.coroutines.CancellationException
import timber.log.Timber
import uniffi.pos_ffi.FdmSeverity

/** Asks the FDM now and answers how serious its state is; null when the engine could not answer. */
internal fun interface FdmProbe {
    suspend fun severity(): FdmSeverity?

    /** The code of the reading [severity] just took (the reason shown by the status sheet); null when there is none. */
    fun code(): String? = null
}

/**
 * The FDM probe of the login screen, over the shared [FdmStore].
 *
 * The Vue screen calls `fdm.checkNow()` and reads `fdm.severity`: the store asks the engine (`fdm_check_now`, called
 * only from the store) and keeps the answer, and the severity it then holds is the one of the check. An FDM that did
 * not answer is a blocking reading, shown as "offline". An engine that is not running or a command that failed took
 * no reading: null, shown as "not configured", unless the store already holds a blocking one.
 */
internal class StoreFdmProbe(
    private val fdm: FdmStore,
) : FdmProbe {
    override suspend fun severity(): FdmSeverity? {
        val answered = fdm.checkNow()
        return fdm.state.value.severity.takeIf { answered || it == FdmSeverity.BLOCKING }
    }

    override fun code(): String? = fdm.state.value.code
}

/**
 * The start-up checks of `runChecks()` in `LoginView.vue` (UX guide 2.3 and 8.1): the devices, listed before
 * the users. A check the engine cannot answer is [CheckState.None]; nothing here throws.
 */
internal class LoginStartupChecks(
    private val gateway: EngineGateway,
    private val fdm: FdmProbe,
) {
    /** The FDM code of the last [CheckId.Fdm] reading, the reason of its status sheet; null when there was none. */
    var fdmCode: String? = null
        private set

    /** Runs the checks in the Vue order; HubRise only when [hubriseEnabled]. */
    suspend fun run(hubriseEnabled: Boolean): List<StartupCheck> = CheckId.entries.mapNotNull { runOne(it, hubriseEnabled) }

    /**
     * One check, the one "Réessayer maintenant" of the status sheet runs again (`probes` of `LoginView.vue`). Null when
     * the device has no line: it is not configured on this till, or [id] is HubRise while HubRise is off.
     */
    suspend fun runOne(
        id: CheckId,
        hubriseEnabled: Boolean,
    ): StartupCheck? =
        when (id) {
            CheckId.Fdm -> fdmCheck()
            CheckId.Ticket -> printerCheck(id) { ticketPrinterAnswer(gateway) }
            // No kitchen line without a kitchen printer, nor once a manager switched the kitchen printing off.
            CheckId.Kitchen -> printerCheck(id) { gateway.call { engine -> engine.checkKitchenPrinter() } }
            // Informative like the printers: a terminal that does not answer never blocks the login.
            CheckId.Terminal -> terminalCheck()
            CheckId.Hubrise -> if (hubriseEnabled) hubriseCheck() else null
        }

    private suspend fun fdmCheck(): StartupCheck {
        val severity = fdm.severity()
        fdmCode = fdm.code()
        return fdmResult(severity)
    }

    private fun fdmResult(severity: FdmSeverity?): StartupCheck =
        when (severity) {
            null -> StartupCheck(CheckId.Fdm, CheckState.None, "check_not_configured")
            FdmSeverity.BLOCKING -> StartupCheck(CheckId.Fdm, CheckState.Err, "check_offline")
            FdmSeverity.WARNING -> StartupCheck(CheckId.Fdm, CheckState.Warn, "check_warning")
            FdmSeverity.INFO -> StartupCheck(CheckId.Fdm, CheckState.Ok, "check_connected")
        }

    /** A printer answers true (ready), false (unreachable) or null (none configured, or no answer): null has no line. */
    private suspend fun printerCheck(
        id: CheckId,
        ask: suspend () -> Boolean?,
    ): StartupCheck? =
        when (quiet(ask)) {
            null -> null
            true -> StartupCheck(id, CheckState.Ok, "check_ready")
            false -> StartupCheck(id, CheckState.Err, "check_unreachable")
        }

    /** The linked card terminal; no line when none is configured (or the engine did not answer). */
    private suspend fun terminalCheck(): StartupCheck? {
        val status = quiet { gateway.call { engine -> engine.checkPaymentTerminal() } }
        return when {
            status == null || !status.configured -> null
            status.busy -> StartupCheck(CheckId.Terminal, CheckState.Warn, "check_payment_busy")
            status.connected -> StartupCheck(CheckId.Terminal, CheckState.Ok, "check_connected")
            else -> StartupCheck(CheckId.Terminal, CheckState.Err, "check_unreachable", status.detail)
        }
    }

    /** The online orders link: linked = token taken and last pull fine; no line when it is not set up. */
    private suspend fun hubriseCheck(): StartupCheck? {
        val status = quiet { gateway.call { engine -> engine.onlineOrdersStatus() } }
        return when {
            status == null -> StartupCheck(CheckId.Hubrise, CheckState.None, "check_not_connected")
            !status.configured -> null
            !status.authError && status.sync.lastError == null -> StartupCheck(CheckId.Hubrise, CheckState.Ok, "check_connected")
            else -> StartupCheck(CheckId.Hubrise, CheckState.Warn, "check_not_connected")
        }
    }

    /** The Vue `.catch(() => null)`: the answer of [block], or null when the engine refused or is not ready. */
    @Suppress("TooGenericExceptionCaught")
    private suspend fun <T> quiet(block: suspend () -> T): T? =
        try {
            block()
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Timber.d(e, "Start-up check not answered")
            null
        }
}
