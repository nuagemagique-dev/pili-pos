package dev.nuagemagique.pilipos.handheld

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.nuagemagique.pilipos.engine.logKind
import dev.nuagemagique.pilipos.ui.format.PosDateTime
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import timber.log.Timber
import uniffi.pos_ffi.HandheldAdminInterface
import uniffi.pos_ffi.HandheldStatus
import uniffi.pos_ffi.PairedDevice
import java.time.Duration
import java.time.Instant

/** The countdown moves every second. */
internal const val HANDHELD_TICK_MS = 1_000L

/** Seconds between two reads of the status: while the code is shown, and otherwise. */
internal const val HANDHELD_PAIRING_POLL_TICKS = 2
internal const val HANDHELD_POLL_TICKS = 10

/**
 * State holder of the waiter handhelds page. Managers only: without one it asks nothing and forgets everything. The
 * engine owns every rule; calls run one after the other, so a status read never overwrites the answer of a change.
 */
@Suppress("TooManyFunctions") // One function per thing the manager can tap.
internal class HandheldViewModel(
    private val entry: HandheldFeatureEntryPoint,
    private val clock: () -> Instant = Instant::now,
) : ViewModel() {
    private val own = MutableStateFlow(HandheldUiState(manager = entry.session().isManager.value, now = clock()))
    private val calls = Mutex()
    private var known: Set<Long> = emptySet()
    private var pollJob: Job? = null

    /** What the page draws. */
    val state: StateFlow<HandheldUiState> = own.asStateFlow()

    init {
        viewModelScope.launch {
            entry.session().isManager.collectLatest { manager ->
                if (!manager) giveUpCode()
                own.value = HandheldUiState(manager = manager, now = clock())
                if (manager) read()
            }
        }
    }

    /** Reads the status again after a failure. */
    fun retry() {
        own.update { it.copy(loadError = null) }
        viewModelScope.launch { read() }
    }

    /** Moves the countdown and reads the status while the page is visible; does nothing when it already runs. */
    fun startPolling() {
        if (pollJob?.isActive == true) return
        pollJob =
            viewModelScope.launch {
                var ticks = 0
                while (isActive) {
                    delay(HANDHELD_TICK_MS)
                    tick()
                    ticks += 1
                    val every = if (own.value.pairing is HandheldPairing.Showing) HANDHELD_PAIRING_POLL_TICKS else HANDHELD_POLL_TICKS
                    if (ticks >= every && own.value.status != null) {
                        ticks = 0
                        read()
                    }
                }
            }
    }

    /** Stops the polling. */
    fun stopPolling() {
        pollJob?.cancel()
        pollJob = null
    }

    /** The switch: on at once, off after a question. */
    fun toggle() {
        val status = own.value.status ?: return
        if (status.enabled) ask(HandheldQuestion.SwitchOff) else change(HandheldPanel.Switch) { it.setEnabled(true) }
    }

    /** Picks [provider]. Worldline charges nobody before [acceptTrial], and a former provider stops at once. */
    fun pickProvider(provider: String) {
        val current = own.value
        if (current.status == null || current.busy || provider == current.provider) return
        val worldline = provider == PROVIDER_WORLDLINE
        if (worldline && current.status.provider == PROVIDER_NONE) {
            own.update { it.copy(worldlineProposed = true, refusal = null) }
            return
        }
        val stored = if (worldline) PROVIDER_NONE else provider
        change(HandheldPanel.Provider, { it.copy(worldlineProposed = worldline) }) { it.setProvider(stored, false) }
    }

    /** "J'accepte l'essai": Worldline is stored as the provider. */
    fun acceptTrial() {
        if (!own.value.mustAccept) return
        change(HandheldPanel.Provider, { it.copy(worldlineProposed = false) }) { it.setProvider(PROVIDER_WORLDLINE, true) }
    }

    /** "Relier un terminal": asks for the name. */
    fun startPairing() = own.update { if (it.canPair) it.copy(pairing = HandheldPairing.Naming, linked = null, refusal = null) else it }

    /** The name was typed: makes the code. */
    fun confirmName(name: String) {
        if (own.value.pairing == HandheldPairing.Naming) showCode(name.trim())
    }

    /** A new code for the same name, once the former one expired. */
    fun newCode() {
        val shown = own.value.pairing as? HandheldPairing.Showing ?: return
        showCode(shown.name)
    }

    /** Closes the dialog; a code on screen is void. */
    fun cancelPairing() {
        giveUpCode()
        own.update { it.copy(pairing = null) }
    }

    /** Asks before [device] is revoked. */
    fun revoke(device: PairedDevice) = ask(HandheldQuestion.Revoke(device))

    /** The answer to the question on screen. */
    fun answer(yes: Boolean) {
        val question = own.value.question ?: return
        own.update { it.copy(question = null) }
        if (!yes) return
        when (question) {
            HandheldQuestion.SwitchOff -> change(HandheldPanel.Switch) { it.setEnabled(false) }
            is HandheldQuestion.Revoke -> change(HandheldPanel.Devices) { it.revoke(question.device.id) }
        }
    }

    /** Shows or hides the revoked handhelds. */
    fun toggleRevoked() = own.update { it.copy(showRevoked = !it.showRevoked) }

    /** The next step of settling a payment; null gives up, and the page reads where it stands. */
    fun resolving(step: HandheldResolving?) {
        own.update { it.copy(resolving = step, resolved = null, refusal = null) }
        if (step == null) viewModelScope.launch { read() }
    }

    /** Settles the payment in the name of the manager, whose PIN is [pin]. Throws the refusal, for the PIN pad. */
    suspend fun confirmResolving(pin: String) {
        val step = own.value.resolving as? HandheldResolving.Pin ?: return
        val id = step.payment.paymentId
        val outcome = step.outcome.manual()
        if (outcome == null) {
            calls.withLock { entry.admins().call { it.acknowledgeConflict(id, pin) } }
            return
        }
        val insz =
            entry
                .session()
                .currentUser.value
                ?.insz
                .orEmpty()
        entry.gateway().call { engine -> engine.eftResolveByHand(id, outcome, RESOLUTION_REASON, insz, pin) }
    }

    /** The engine took it: says what follows. */
    fun resolved() {
        val step = own.value.resolving as? HandheldResolving.Pin ?: return
        own.update {
            it.copy(
                resolving = null,
                resolved = HandheldResolved(step.outcome.done, step.payment.tableLabel),
                payments = it.payments.filter { payment -> payment.paymentId != step.payment.paymentId },
            )
        }
        viewModelScope.launch { read() }
    }

    /** The text of a refusal in the language of the till. */
    fun textOf(failure: Throwable): String {
        val lang = entry.settings().language.value
        val refusal = handheldRefusalText(handheldCode(failure))
        return if (refusal != null) entry.catalog().text(refusal, lang) else entry.errors().text(failure, lang)
    }

    override fun onCleared() = giveUpCode()

    private fun ask(question: HandheldQuestion) = own.update { if (it.busy) it else it.copy(question = question, refusal = null) }

    /** The code of the page is void at the till too, also when the page is already gone. */
    private fun giveUpCode() {
        val shown = own.value.pairing as? HandheldPairing.Showing ?: return
        if (shown.expired) return
        entry.scope().launch { attempt { it.cancelPairing() }.onFailure { log(it) } }
    }

    private fun showCode(name: String) {
        val preparing = HandheldPairing.Preparing(name)
        known =
            own.value.status
                ?.devices
                .orEmpty()
                .map { it.id }
                .toSet()
        own.update { it.copy(pairing = preparing) }
        viewModelScope.launch {
            val made =
                attempt { admin ->
                    val view = admin.beginPairing(name)
                    val expiresAt = requireNotNull(PosDateTime.parseTimestamp(view.expiresAt)) { "expires_at" }
                    HandheldPairing.Showing(view.deviceName, entry.helpers().qrMatrix(view.qrText), expiresAt, left(expiresAt))
                }
            made.fold(
                onSuccess = { showing ->
                    val shown = own.value.pairing === preparing
                    if (shown) own.update { it.copy(pairing = showing) } else attempt { it.cancelPairing() }.onFailure { log(it) }
                },
                onFailure = { failure ->
                    own.update { it.copy(pairing = null, refusal = HandheldPanel.Devices to textOf(failure)) }
                },
            )
        }
    }

    /** Runs one change; [after] adjusts the state when the engine took it. */
    private fun change(
        panel: HandheldPanel,
        after: (HandheldUiState) -> HandheldUiState = { it },
        block: suspend (HandheldAdminInterface) -> HandheldStatus,
    ) {
        if (own.value.busy) return
        own.update { it.copy(busy = true, refusal = null, linked = null, resolved = null) }
        viewModelScope.launch {
            attempt(block).fold(
                onSuccess = { status ->
                    own.update { after(it.copy(status = status, now = clock())) }
                    readPayments()
                },
                onFailure = { failure -> own.update { it.copy(refusal = panel to textOf(failure)) } },
            )
            own.update { it.copy(busy = false) }
        }
    }

    private suspend fun read() {
        attempt { it.status() }.fold(
            onSuccess = { status -> own.update { withStatus(it, status) } },
            onFailure = { failure ->
                log(failure)
                // Once shown, the page keeps its last status: one missed read is no news.
                own.update { if (it.status == null && it.manager) it.copy(loadError = textOf(failure)) else it }
            },
        )
        readPayments()
    }

    /** The payments to look at, when the status counts some; a missed read keeps the last ones. */
    private suspend fun readPayments() {
        val status = own.value.status ?: return
        if (status.openPayments == 0u) return own.update { it.copy(payments = emptyList()) }
        attempt { it.openPayments() }.fold(
            onSuccess = { payments -> own.update { if (it.manager) it.copy(payments = payments) else it } },
            onFailure = ::log,
        )
    }

    private fun withStatus(
        current: HandheldUiState,
        status: HandheldStatus,
    ): HandheldUiState {
        if (!current.manager) return current
        val fresh = current.copy(status = status, loadError = null, now = clock())
        val arrived = status.devices.firstOrNull { !it.revoked && it.id !in known }
        return if (current.pairing is HandheldPairing.Showing && arrived != null) {
            fresh.copy(pairing = null, linked = arrived.name)
        } else {
            fresh
        }
    }

    private fun tick() =
        own.update {
            val shown = it.pairing as? HandheldPairing.Showing
            val moved = shown?.copy(secondsLeft = left(shown.expiresAt))
            it.copy(now = clock(), pairing = moved?.let { code -> if (code.expired) code.copy(matrix = null) else code } ?: it.pairing)
        }

    private fun left(until: Instant): Long = Duration.between(clock(), until).seconds.coerceAtLeast(0L)

    private fun log(failure: Throwable) = Timber.w("Handheld page: %s", logKind(failure))

    @Suppress("TooGenericExceptionCaught")
    private suspend fun <T> attempt(block: suspend (HandheldAdminInterface) -> T): Result<T> =
        try {
            Result.success(calls.withLock { entry.admins().call(block) })
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Result.failure(e)
        }
}
