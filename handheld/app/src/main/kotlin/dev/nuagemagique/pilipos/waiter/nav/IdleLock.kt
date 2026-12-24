package dev.nuagemagique.pilipos.waiter.nav

import dev.nuagemagique.pilipos.waiter.core.UserView
import dev.nuagemagique.pilipos.waiter.data.AppStore
import dev.nuagemagique.pilipos.waiter.data.LockReason
import dev.nuagemagique.pilipos.waiter.di.ApplicationScope
import dev.nuagemagique.pilipos.waiter.di.MonotonicClock
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import javax.inject.Inject
import javax.inject.Singleton

private const val WARNING_SECONDS = 30L
private const val TICK_MS = 500L
private const val MS_PER_SECOND = 1000L
private const val SECONDS_PER_MINUTE = 60

/** Follows who works here, and locks the screen when nobody touches it for `idle_lock_seconds`. Drafts are kept. */
@Singleton
class IdleLock
    @Inject
    constructor(
        private val store: AppStore,
        private val navigator: Navigator,
        private val clock: MonotonicClock,
        @param:ApplicationScope private val scope: CoroutineScope,
    ) {
        private val state = MutableStateFlow<Int?>(null)
        private var touchedAt = 0L

        /** True while the time stands still: from the charge until the ticket is done. */
        var paused: () -> Boolean = { false }

        /** The seconds left, during the last [WARNING_SECONDS] only. */
        val warning: StateFlow<Int?> = state.asStateFlow()

        init {
            scope.launch {
                var last: UserView? = null
                store.app.map { it.user }.distinctUntilChanged().collectLatest { user ->
                    // Whatever ended the session, the same person comes back to their table.
                    if (user != null) navigator.loggedIn(user.name) else last?.let { navigator.locked(it.name) }
                    last = user
                    state.value = null
                    touchedAt = clock.nowMs()
                    if (user != null && user.idleLockSeconds > 0u) watch(user)
                }
            }
        }

        /** Somebody touched the screen. Too late when the time is over: the device slept meanwhile. */
        fun touch() {
            val user = store.app.value.user ?: return
            if (!paused() && user.idleLockSeconds > 0u && left(user) <= 0L) return
            touchedAt = clock.nowMs()
            state.value = null
        }

        private fun left(user: UserView): Long = user.idleLockSeconds.toLong() * MS_PER_SECOND - (clock.nowMs() - touchedAt)

        private suspend fun watch(user: UserView) {
            while (true) {
                if (paused()) touchedAt = clock.nowMs()
                val left = left(user)
                if (left <= 0L) {
                    // In the scope of the app: this loop ends with the session.
                    scope.launch { store.lock(LockReason.Idle(user.idleLockSeconds.toInt() / SECONDS_PER_MINUTE)) }
                    return
                }
                state.value = ((left + MS_PER_SECOND - 1) / MS_PER_SECOND).takeIf { it <= WARNING_SECONDS }?.toInt()
                delay(TICK_MS)
            }
        }
    }
