package dev.nuagemagique.pilipos.ui.scaffold

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map

/**
 * A [LaunchedEffect] that runs [block] only while the screen is shown: cancelled when its lifecycle stops (another
 * window in front, screen off), started again when it is back. A plain effect goes on in a window nobody sees, and a
 * second one of the app then asks the devices at the same time as the first. It stays in the coroutine context of the
 * composition, so a stop needs no frame.
 */
@Composable
internal fun LaunchedWhileStarted(
    vararg keys: Any?,
    block: suspend () -> Unit,
) {
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val current by rememberUpdatedState(block)
    LaunchedEffect(lifecycle, *keys) {
        lifecycle.currentStateFlow
            .map { it.isAtLeast(Lifecycle.State.STARTED) }
            .distinctUntilChanged()
            .collectLatest { shown -> if (shown) current() }
    }
}
