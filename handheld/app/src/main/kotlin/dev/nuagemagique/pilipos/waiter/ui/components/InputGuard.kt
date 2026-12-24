package dev.nuagemagique.pilipos.waiter.ui.components

import android.os.SystemClock
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.staticCompositionLocalOf

/** How long the main buttons ignore touches after a change of screen or sheet, in milliseconds. */
const val INPUT_GUARD_MS: Long = 600L

/**
 * The main buttons of successive screens share a place: the second tap of a double tap must not reach the next one
 * (UX section 1, "Double tap and accidental payment").
 */
class InputGuard(
    private val holdMs: Long = INPUT_GUARD_MS,
    private val now: () -> Long = SystemClock::uptimeMillis,
) {
    private var changedAt = Long.MIN_VALUE / 2

    /** The screen changed under the finger. */
    fun changed() {
        changedAt = now()
    }

    /** True when a touch counts. */
    fun accepts(): Boolean = now() - changedAt >= holdMs
}

val LocalInputGuard = staticCompositionLocalOf { InputGuard() }

/** Restarts the guard when this composable, a screen or a sheet with the identity [key], comes and when it goes. */
@Composable
fun GuardInput(key: Any?) {
    val guard = LocalInputGuard.current
    DisposableEffect(guard, key) {
        guard.changed()
        onDispose { guard.changed() }
    }
}
