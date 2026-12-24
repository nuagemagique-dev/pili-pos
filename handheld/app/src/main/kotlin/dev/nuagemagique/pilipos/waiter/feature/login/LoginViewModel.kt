package dev.nuagemagique.pilipos.waiter.feature.login

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dagger.hilt.android.lifecycle.HiltViewModel
import dev.nuagemagique.pilipos.waiter.core.ErrorView
import dev.nuagemagique.pilipos.waiter.core.Phase
import dev.nuagemagique.pilipos.waiter.core.StaffMember
import dev.nuagemagique.pilipos.waiter.data.Answer
import dev.nuagemagique.pilipos.waiter.data.AppStore
import dev.nuagemagique.pilipos.waiter.i18n.Codes
import dev.nuagemagique.pilipos.waiter.ui.components.NumPadKey
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import javax.inject.Inject

/** Digits of a PIN. */
const val PIN_LENGTH: Int = 4

private const val RETRY_MS = 5000L
private const val MS_PER_SECOND = 1000L

/** The PIN of [member]; the digits never leave this class but for the login. */
data class PinState(
    val member: StaffMember,
    val digits: Int = 0,
    val checking: Boolean = false,
    val error: ErrorView? = null,
    /** Grows with each wrong PIN, for the shake. */
    val refusals: Int = 0,
    /** Seconds the pad stays locked. */
    val lockedFor: Int = 0,
) {
    val enabled: Boolean get() = !checking && lockedFor == 0
}

data class LoginState(
    /** Null until the till gave them. */
    val staff: List<StaffMember>? = null,
    val error: ErrorView? = null,
    val pin: PinState? = null,
)

/** The people of the till and their PIN. */
@HiltViewModel
class LoginViewModel
    @Inject
    constructor(
        private val store: AppStore,
    ) : ViewModel() {
        private val state = MutableStateFlow(LoginState())
        private var typed = ""

        /** The countdown of a locked PIN: it belongs to the person on the screen. */
        private var countdown: Job? = null

        val login: StateFlow<LoginState> = state.asStateFlow()

        init {
            viewModelScope.launch {
                combine(store.app, store.tablesTick) { app, _ -> (app.phase is Phase.LoggedOut) to app.online }
                    .distinctUntilChanged()
                    .collectLatest { (loggedOut, _) -> if (loggedOut) loadStaff() else forget() }
            }
        }

        private fun forget() {
            countdown?.cancel()
            typed = ""
            state.update { it.copy(pin = null) }
        }

        /** Reads the people, again every 5 s until the till answers. */
        private suspend fun loadStaff() {
            while (true) {
                when (val answer = store.ask { it.staff() }) {
                    is Answer.Ok -> {
                        state.update { it.copy(staff = answer.value, error = null) }
                        return
                    }
                    is Answer.Failed -> state.update { it.copy(error = answer.error) }
                }
                delay(RETRY_MS)
            }
        }

        fun choose(member: StaffMember) {
            countdown?.cancel()
            typed = ""
            state.update { it.copy(pin = PinState(member)) }
        }

        fun back() {
            if (state.value.pin?.checking != true) forget()
        }

        /** A key of the pad; the 4th digit logs in. */
        fun key(key: NumPadKey) {
            val pin = state.value.pin?.takeIf { it.enabled } ?: return
            typed =
                when (key) {
                    NumPadKey.Clear -> ""
                    NumPadKey.Backspace -> typed.dropLast(1)
                    is NumPadKey.Digit -> (typed + key.digit).take(PIN_LENGTH)
                }
            state.update { it.copy(pin = pin.copy(digits = typed.length, error = null)) }
            if (typed.length == PIN_LENGTH) logIn(pin.member)
        }

        private fun logIn(member: StaffMember) {
            val pin = typed
            typed = ""
            state.update { it.copy(pin = it.pin?.copy(checking = true)) }
            viewModelScope.launch {
                when (val answer = store.ask { it.login(member.staffId, pin) }) {
                    is Answer.Ok -> store.refreshPhase()
                    is Answer.Failed -> refused(answer.error)
                }
            }
        }

        private suspend fun refused(error: ErrorView) {
            val pin = state.value.pin ?: return
            state.update { it.copy(pin = pin.copy(digits = 0, checking = false, error = error, refusals = pin.refusals + 1)) }
            when (error.code) {
                Codes.PIN_LOCKED -> {
                    countdown?.cancel()
                    countdown = viewModelScope.launch { countDown(error) }
                }
                // The till restarted: its list has new numbers.
                "user_unknown" -> {
                    forget()
                    state.update { it.copy(error = error) }
                    loadStaff()
                }
            }
        }

        private suspend fun countDown(error: ErrorView) {
            var left = error.params["seconds"]?.toIntOrNull() ?: return
            while (left > 0) {
                val shown = error.copy(params = error.params + ("seconds" to left.toString()))
                state.update { it.copy(pin = it.pin?.copy(lockedFor = left, error = shown)) }
                delay(MS_PER_SECOND)
                left--
            }
            state.update { it.copy(pin = it.pin?.copy(lockedFor = 0, error = null)) }
        }
    }
