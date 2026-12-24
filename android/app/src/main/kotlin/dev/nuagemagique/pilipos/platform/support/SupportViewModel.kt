package dev.nuagemagique.pilipos.platform.support

import androidx.annotation.StringRes
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.nuagemagique.pilipos.R
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** What the remote support screen shows. */
data class SupportUiState(
    /** Null until it is known. */
    val available: Boolean? = null,
    val session: SupportSession? = null,
    val askingPin: Boolean = false,
    /** The text of the last failure to open RustDesk. */
    @param:StringRes val problem: Int? = null,
)

/** What the operator can do on the remote support screen. */
internal data class SupportCallbacks(
    val onBack: () -> Unit = {},
    val onStart: () -> Unit = {},
    val onShow: () -> Unit = {},
    val onStop: () -> Unit = {},
    val onPin: suspend (String) -> Unit = {},
    val onPinClose: () -> Unit = {},
    val describeError: (Throwable) -> String = { it.message.orEmpty() },
)

/** The text of [problem]. */
@StringRes
internal fun problemText(problem: SupportProblem): Int =
    when (problem) {
        SupportProblem.NOT_OWNER -> R.string.plat_support_not_owner
        SupportProblem.NOT_INSTALLED -> R.string.plat_support_not_installed
        SupportProblem.NOT_GENUINE -> R.string.plat_support_not_genuine
        SupportProblem.NOT_OPENED -> R.string.plat_support_not_opened
    }

/** Drives the remote support screen: ask the manager's PIN, start, show RustDesk again, stop. */
internal class SupportViewModel(
    private val support: RemoteSupport,
    private val currentInsz: () -> String?,
) : ViewModel() {
    private val own = MutableStateFlow(SupportUiState())

    /** What the screen draws. */
    val state: StateFlow<SupportUiState> =
        combine(own, support.session) { base, session -> base.copy(session = session) }
            .stateIn(viewModelScope, SharingStarted.Eagerly, SupportUiState(session = support.session.value))

    init {
        refresh()
    }

    /** Opens the PIN pad. */
    fun ask() = own.update { it.copy(askingPin = true, problem = null) }

    /** Closes the PIN pad. */
    fun closePin() = own.update { it.copy(askingPin = false) }

    /** Starts the session with [pin]; a PIN the engine refuses is thrown, for the pad to show. */
    suspend fun submitPin(pin: String) {
        val insz = currentInsz() ?: return
        try {
            support.start(insz, pin)
        } catch (e: SupportToolException) {
            fail(e)
        }
    }

    /** Shows RustDesk again. */
    fun show() {
        viewModelScope.launch {
            try {
                support.show()
            } catch (e: SupportToolException) {
                fail(e)
            }
        }
    }

    /** Ends the session. */
    fun stop() {
        viewModelScope.launch { support.stop() }
    }

    private fun refresh() {
        viewModelScope.launch {
            val available = support.isAvailable()
            own.update { it.copy(available = available) }
        }
    }

    private fun fail(e: SupportToolException) = own.update { it.copy(problem = problemText(e.problem)) }
}
