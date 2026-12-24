package dev.nuagemagique.pilipos.waiter.ui.feedback

import dev.nuagemagique.pilipos.waiter.di.ApplicationScope
import dev.nuagemagique.pilipos.waiter.i18n.UiText
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import javax.inject.Inject
import javax.inject.Singleton

/** How long a message that is not an error stays, in milliseconds. */
const val TOAST_TTL_MS: Long = 3000L

/** One message. An [error] stays until it is tapped. */
data class Toast(
    val id: Long,
    val text: UiText,
    val error: Boolean,
)

/** The messages under the header, the last one on top of the others. */
@Singleton
class ToastStore
    @Inject
    constructor(
        @param:ApplicationScope private val scope: CoroutineScope,
    ) {
        private var nextId = 1L
        private val state = MutableStateFlow<Toast?>(null)
        val toast: StateFlow<Toast?> = state.asStateFlow()

        fun success(text: UiText) {
            val shown = show(text, error = false)
            scope.launch {
                delay(TOAST_TTL_MS)
                dismiss(shown.id)
            }
        }

        fun error(text: UiText) {
            show(text, error = true)
        }

        fun dismiss(id: Long) = state.update { it?.takeIf { toast -> toast.id != id } }

        private fun show(
            text: UiText,
            error: Boolean,
        ): Toast = Toast(nextId++, text, error).also { state.value = it }
    }
