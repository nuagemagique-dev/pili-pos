package dev.nuagemagique.pilipos.waiter.data

import dev.nuagemagique.pilipos.waiter.core.ClientEvent
import dev.nuagemagique.pilipos.waiter.core.ErrorView
import dev.nuagemagique.pilipos.waiter.core.HandheldClientInterface
import dev.nuagemagique.pilipos.waiter.core.HandheldException
import dev.nuagemagique.pilipos.waiter.core.InternalException
import dev.nuagemagique.pilipos.waiter.core.Phase
import dev.nuagemagique.pilipos.waiter.core.Provider
import dev.nuagemagique.pilipos.waiter.core.StatusView
import dev.nuagemagique.pilipos.waiter.core.UserView
import dev.nuagemagique.pilipos.waiter.di.ApplicationScope
import dev.nuagemagique.pilipos.waiter.di.IoDispatcher
import dev.nuagemagique.pilipos.waiter.i18n.Codes
import dev.nuagemagique.pilipos.waiter.i18n.errorOf
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import timber.log.Timber
import javax.inject.Inject
import javax.inject.Singleton

/** What a call of the core gave. */
sealed interface Answer<out T> {
    data class Ok<T>(
        val value: T,
    ) : Answer<T>

    data class Failed(
        val error: ErrorView,
    ) : Answer<Nothing>
}

/** The value, or null after a failure. */
fun <T> Answer<T>.valueOrNull(): T? = (this as? Answer.Ok)?.value

/** The error, or null after a success. */
fun Answer<*>.errorOrNull(): ErrorView? = (this as? Answer.Failed)?.error

/** Why the login screen is back. */
sealed interface LockReason {
    data class Idle(
        val minutes: Int,
    ) : LockReason

    data object SessionExpired : LockReason
}

/** The state of the device and of its link. Everything a screen needs before its own data. */
data class AppState(
    /** Null while the core opens. */
    val phase: Phase? = null,
    /** The core could not open: nothing works. */
    val broken: ErrorView? = null,
    val updateNeeded: Boolean = false,
    val online: Boolean = true,
    val fdmConnected: Boolean = true,
    val training: Boolean = false,
    /** The last known answer of `status`. */
    val status: StatusView? = null,
    val lockReason: LockReason? = null,
    /** The till took this device off its list. */
    val removed: Boolean = false,
) {
    val user: UserView? get() = (phase as? Phase.LoggedIn)?.user
    val simulator: Boolean get() = status?.provider == Provider.SIMULATOR
}

/** The one owner of the client core: it opens it, follows its events and runs its calls off the main thread. */
@Singleton
class AppStore
    @Inject
    constructor(
        private val opener: ClientOpener,
        @param:ApplicationScope private val scope: CoroutineScope,
        @param:IoDispatcher private val io: CoroutineDispatcher,
    ) {
        private val opened = CompletableDeferred<HandheldClientInterface>()
        private val state = MutableStateFlow(AppState())
        private val tables = MutableStateFlow(0L)
        private val menu = MutableStateFlow(0L)
        private val payments = MutableSharedFlow<String>(extraBufferCapacity = PAYMENT_EVENTS)
        private var started = false

        /** The manager is unlinking the device here: the event that follows is no surprise. */
        private var forgetting = false

        val app: StateFlow<AppState> = state.asStateFlow()

        /** Grows each time the plan has to be read again. */
        val tablesTick: StateFlow<Long> = tables.asStateFlow()

        /** Grows each time the menu has to be read again. */
        val menuTick: StateFlow<Long> = menu.asStateFlow()

        /** The references of the payments to read again. */
        val paymentChanges: SharedFlow<String> = payments.asSharedFlow()

        val serial: String? get() = opener.serial

        /** Opens the core once; every call waits for it. */
        fun start() {
            if (started) return
            started = true
            scope.launch {
                when (val client = guarded { opener.open() }) {
                    is Answer.Failed -> state.update { it.copy(broken = client.error) }
                    is Answer.Ok -> {
                        opened.complete(client.value)
                        refreshPhase()
                        follow(client.value)
                    }
                }
            }
        }

        /** Runs [call] on the core, off the main thread. */
        suspend fun <T> ask(call: suspend (HandheldClientInterface) -> T): Answer<T> {
            val client = opened.await()
            val answer = guarded { call(client) }
            if (answer.errorOrNull()?.code == Codes.PROTOCOL_UNSUPPORTED) state.update { it.copy(updateNeeded = true) }
            return answer
        }

        /** Reads the phase again, after a login or a pairing. */
        suspend fun refreshPhase() {
            val phase = ask { it.phase() }.valueOrNull() ?: return
            state.update { now ->
                now.copy(
                    phase = phase,
                    lockReason = now.lockReason.takeIf { phase is Phase.LoggedOut },
                    removed = now.removed && phase is Phase.Unpaired,
                )
            }
        }

        /** Asks the till for the state of the account sheet. */
        suspend fun refreshStatus(): Answer<StatusView> {
            val answer = ask { it.status() }
            answer.valueOrNull()?.let { status ->
                state.update { it.copy(status = status, fdmConnected = status.fdmConnected, training = status.training) }
            }
            return answer
        }

        /** Ends the session; the screen locks at once, also without the till. */
        suspend fun lock(reason: LockReason?) {
            ask { it.logout() }
            state.update { it.copy(lockReason = reason) }
            refreshPhase()
        }

        /** Unlinks the device from the till. */
        suspend fun forgetTill(): Answer<Unit> {
            forgetting = true
            val answer = ask { it.forgetTill() }
            if (answer is Answer.Failed) forgetting = false else refreshPhase()
            return answer
        }

        private suspend fun follow(client: HandheldClientInterface) {
            while (true) {
                when (val event = client.nextEvent()) {
                    ClientEvent.TablesChanged -> tables.update { it + 1 }
                    ClientEvent.MenuChanged -> menu.update { it + 1 }
                    is ClientEvent.PaymentChanged -> payments.emit(event.reference)
                    is ClientEvent.Link -> linkChanged(event)
                    ClientEvent.SessionExpired -> {
                        state.update { it.copy(lockReason = LockReason.SessionExpired) }
                        refreshPhase()
                    }
                    ClientEvent.Unpaired -> {
                        state.update { it.copy(removed = !forgetting, status = null) }
                        forgetting = false
                        refreshPhase()
                    }
                    ClientEvent.Closed -> return
                }
            }
        }

        private fun linkChanged(link: ClientEvent.Link) {
            val back = link.online && !state.value.online
            state.update {
                it.copy(
                    online = link.online,
                    // Unknown without the till: only the link is shown as down.
                    fdmConnected = if (link.online) link.fdmConnected else it.fdmConnected,
                    training = link.training,
                    updateNeeded = it.updateNeeded && !link.online,
                )
            }
            if (back) {
                tables.update { it + 1 }
                menu.update { it + 1 }
            }
            if (link.online) scope.launch { refreshStatus() }
        }

        private suspend fun <T> guarded(work: suspend () -> T): Answer<T> =
            try {
                Answer.Ok(withContext(io) { work() })
            } catch (e: HandheldException) {
                Answer.Failed(viewOf(e))
            } catch (e: InternalException) {
                Timber.e(e, "client core")
                Answer.Failed(errorOf(Codes.INTERNAL))
            }

        private companion object {
            const val PAYMENT_EVENTS = 64
        }
    }

private fun viewOf(error: HandheldException): ErrorView =
    when (error) {
        is HandheldException.Offline -> errorOf(Codes.OFFLINE)
        is HandheldException.Server -> error.error
        is HandheldException.Local -> errorOf(error.code)
        is HandheldException.Closed -> errorOf(Codes.INTERNAL)
    }
