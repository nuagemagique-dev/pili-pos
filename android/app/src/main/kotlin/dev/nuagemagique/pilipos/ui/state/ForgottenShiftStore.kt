package dev.nuagemagique.pilipos.ui.state

import dev.nuagemagique.pilipos.di.ApplicationScope
import dev.nuagemagique.pilipos.engine.EngineGateway
import dev.nuagemagique.pilipos.i18n.MessageCatalog
import dev.nuagemagique.pilipos.ui.feedback.ErrorPresenter
import dev.nuagemagique.pilipos.ui.feedback.ToastStore
import dev.nuagemagique.pilipos.ui.feedback.ToastVariant
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import timber.log.Timber
import uniffi.pos_ffi.ForgottenShift
import uniffi.pos_ffi.SocialResult
import javax.inject.Inject
import javax.inject.Singleton

/** The question asked to the person logged in about the [shift] they forgot to end. */
data class ForgottenShiftPrompt(
    val shift: ForgottenShift,
    /** The departure is being signed. */
    val busy: Boolean = false,
    /** Why the last try was refused, shown under the hour. */
    val error: String? = null,
)

/**
 * "Fin de service oubliée": after each login, whatever its way (PIN, badge, one tap switch), the engine is asked whether
 * this person is still on shift since an earlier day. The question never holds the login back: a failed read is only
 * logged. "Plus tard" signs nothing and the next login asks again. The engine has no such shift in training mode.
 */
@Singleton
@Suppress("LongParameterList") // Its collaborators, injected.
class ForgottenShiftStore
    @Inject
    constructor(
        private val gateway: EngineGateway,
        session: SessionStore,
        private val settings: PosSettingsStore,
        private val errors: ErrorPresenter,
        private val toasts: ToastStore,
        private val catalog: MessageCatalog,
        @ApplicationScope private val scope: CoroutineScope,
    ) {
        private val mutablePrompt = MutableStateFlow<ForgottenShiftPrompt?>(null)

        /** The question on screen, or null. */
        val prompt: StateFlow<ForgottenShiftPrompt?> = mutablePrompt.asStateFlow()

        init {
            scope.launch(start = CoroutineStart.UNDISPATCHED) {
                session.currentUser.collectLatest { user ->
                    mutablePrompt.value = null
                    if (user != null) mutablePrompt.value = read()?.let { ForgottenShiftPrompt(it) }
                }
            }
        }

        @Suppress("TooGenericExceptionCaught")
        private suspend fun read(): ForgottenShift? =
            try {
                gateway.call { engine -> engine.getForgottenShift() }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Timber.w(e, "Forgotten shift not read")
                null
            }

        /** "Plus tard": nothing is signed, the next login asks again. */
        fun later() = mutablePrompt.update { if (it?.busy == true) it else null }

        /**
         * Keeps [leftAt] ("HH:MM") for the payroll and has the departure, then the arrival of today, signed. A refusal, of
         * the engine or of the FDM, stays on the question, to be tried again. It goes on when the screen is left.
         */
        fun close(leftAt: String) {
            val asked = mutablePrompt.value
            if (asked == null || asked.busy) return
            mutablePrompt.value = asked.copy(busy = true, error = null)
            scope.launch {
                val refused = sign(leftAt)
                // Another person may be logged in by now: their question is not this one's.
                mutablePrompt.update { now ->
                    when {
                        now?.shift?.shiftId != asked.shift.shiftId -> now
                        refused == null -> null
                        else -> asked.copy(busy = false, error = refused)
                    }
                }
                if (refused == null) {
                    val text = catalog.text("settings_presence_done_out", settings.language.value, mapOf("name" to asked.shift.name))
                    toasts.show(text, ToastVariant.Success)
                }
            }
        }

        /** Null once signed, else the text of the refusal. */
        @Suppress("TooGenericExceptionCaught")
        private suspend fun sign(leftAt: String): String? =
            try {
                val result: SocialResult = gateway.call { engine -> engine.closeForgottenShift(leftAt) }
                if (result.success) null else errors.textRaw(result.error, settings.language.value)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                errors.text(e, settings.language.value)
            }
    }
