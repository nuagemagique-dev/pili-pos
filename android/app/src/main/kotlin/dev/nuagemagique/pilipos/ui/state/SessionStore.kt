package dev.nuagemagique.pilipos.ui.state

import dev.nuagemagique.pilipos.di.ApplicationScope
import dev.nuagemagique.pilipos.engine.EngineEvents
import dev.nuagemagique.pilipos.engine.EngineGateway
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import timber.log.Timber
import uniffi.pos_ffi.IdleLockWarning
import uniffi.pos_ffi.LockOutcome
import uniffi.pos_ffi.LockReason
import uniffi.pos_ffi.PosEvent
import uniffi.pos_ffi.PresenceFailed
import uniffi.pos_ffi.PresenceRegistered
import uniffi.pos_ffi.SessionLocked
import uniffi.pos_ffi.SocialResult
import uniffi.pos_ffi.StaffSwitch
import uniffi.pos_ffi.User
import uniffi.pos_ffi.UserRole
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import java.util.concurrent.atomic.AtomicReference
import javax.inject.Inject
import javax.inject.Singleton

/** The answer of `end_shift`: whether the clock-out (S event) was registered. */
typealias EndShiftResult = SocialResult

/**
 * The idle lock is near (UX audit L4): the engine said the till locks in [lockInMs] milliseconds. [sequence] tells two
 * warnings with the same time left apart, so the countdown restarts for the second one.
 */
data class IdleWarning(
    val lockInMs: Long,
    val sequence: Long,
)

/** Milliseconds in a minute, for the "locked after N min" line. */
private const val MS_PER_MINUTE = 60_000L

/**
 * The minutes the login screen names after an idle lock (`Math.max(1, Math.round(ms / 60000))` of `auth.ts`), or null
 * when the lock was not an idle one or the engine gave no delay.
 */
internal fun idleLockedMinutes(
    reason: LockReason,
    idleAfterMs: Long?,
): Int? =
    if (reason == LockReason.IDLE && idleAfterMs != null && idleAfterMs > 0L) {
        maxOf(1L, (idleAfterMs + MS_PER_MINUTE / 2) / MS_PER_MINUTE).toInt()
    } else {
        null
    }

/**
 * Who is logged in (port of `ui/src/stores/auth.ts`).
 *
 * The engine owns the session; this keeps the [User] it answered so the screens can show the operator and hide
 * what the role may not do (the backend enforces it). No toast is shown here: the screens collect
 * [presenceFailures] and [sessionLocked] and show them.
 */
@Suppress("TooManyFunctions")
@Singleton
class SessionStore
    @Inject
    constructor(
        private val gateway: EngineGateway,
        events: EngineEvents,
        @ApplicationScope scope: CoroutineScope,
    ) {
        private val mutableUser = MutableStateFlow<User?>(null)
        private val mutableManager = MutableStateFlow(false)
        private val mutablePayment = MutableStateFlow(false)
        private val mutableLocked =
            MutableSharedFlow<SessionLocked>(extraBufferCapacity = EVENT_BUFFER, onBufferOverflow = BufferOverflow.DROP_OLDEST)
        private val mutablePresence =
            MutableSharedFlow<PresenceFailed>(extraBufferCapacity = EVENT_BUFFER, onBufferOverflow = BufferOverflow.DROP_OLDEST)
        private val mutableRegistered =
            MutableSharedFlow<PresenceRegistered>(extraBufferCapacity = EVENT_BUFFER, onBufferOverflow = BufferOverflow.DROP_OLDEST)

        // Who was logged in when the engine last locked the till for inactivity (T6), taken once at the next login.
        private val idleLockedUser = AtomicReference<String?>(null)

        // True while lock() runs: the session-locked event it causes is handled by the caller, not re-emitted.
        private val locking = AtomicBoolean(false)

        /** The logged-in operator; null on the login screen. */
        val currentUser: StateFlow<User?> = mutableUser.asStateFlow()

        /** True for an administrator. */
        val isManager: StateFlow<Boolean> = mutableManager.asStateFlow()

        /** True for the roles that may take a payment (administrator, cashier). */
        val canTakePayment: StateFlow<Boolean> = mutablePayment.asStateFlow()

        /** The clock-in queued by a login failed; never blocks anything. */
        val presenceFailures: SharedFlow<PresenceFailed> = mutablePresence.asSharedFlow()

        /** A clock-in queued by a login was registered (a retry, or a later login): its failure toast can go. */
        val presenceRegistrations: SharedFlow<PresenceRegistered> = mutableRegistered.asSharedFlow()

        /** The engine locked the session by itself (idle): the user is already cleared, the caller leaves the screen. */
        val sessionLocked: SharedFlow<SessionLocked> = mutableLocked.asSharedFlow()

        private val mutableLost = MutableSharedFlow<Unit>(extraBufferCapacity = EVENT_BUFFER, onBufferOverflow = BufferOverflow.DROP_OLDEST)

        /**
         * After missed events ([PosEvent.Resync]) the engine had no session any more while this still kept a user
         * (a lock event was lost): the user is already cleared, the shell goes to the login screen.
         */
        val sessionLost: SharedFlow<Unit> = mutableLost.asSharedFlow()

        private val mutableStaffSwitch = MutableStateFlow(StaffSwitch(enabled = false, ready = emptyList()))

        /**
         * The option "one tap once clocked in" of this restaurant, off until the engine said otherwise, and the people
         * whose name alone opens their session, as last read. While it is on, the screens try a manager's action without
         * the PIN first: the engine decides, and answers `pin_required` when the PIN is still needed.
         */
        val staffSwitch: StateFlow<StaffSwitch> = mutableStaffSwitch.asStateFlow()

        private val mutableIdleWarning = MutableStateFlow<IdleWarning?>(null)
        private val mutableIdleLockedMin = MutableStateFlow<Int?>(null)
        private val warningSequence = AtomicLong(0)

        /**
         * The idle lock is near: the countdown banner shows while this is set. The engine owns the lock and says when
         * to warn (`idle-lock-warning`); it ends the warning when the operator is active again.
         */
        val idleWarning: StateFlow<IdleWarning?> = mutableIdleWarning.asStateFlow()

        /** Minutes of inactivity after which the engine last locked the till; the login screen says so until a login. */
        val idleLockedAfterMin: StateFlow<Int?> = mutableIdleLockedMin.asStateFlow()

        init {
            // Subscribed before any call (no replay): UNDISPATCHED registers the collector right here.
            scope.launch(start = CoroutineStart.UNDISPATCHED) {
                events.events.collect { event ->
                    when (event) {
                        is PosEvent.PresenceFailed -> mutablePresence.tryEmit(event.failure)
                        is PosEvent.PresenceRegistered -> mutableRegistered.tryEmit(event.registered)
                        is PosEvent.SessionLocked -> onSessionLocked(event.locked)
                        is PosEvent.IdleLockWarning -> onIdleWarning(event.warning)
                        is PosEvent.Resync -> reconcile()
                        else -> Unit
                    }
                }
            }
            // The engine went away (closed, device mismatch, fatal): nobody is logged in any more. UNDISPATCHED so the
            // collector is subscribed when the constructor returns; a first value of false clears nothing.
            scope.launch(start = CoroutineStart.UNDISPATCHED) {
                gateway.ready.collect { ready -> if (ready) loadStaffSwitch() else forget() }
            }
        }

        /** Logs in with [insz] and [pin] (null for an operator without a PIN). A refusal propagates for the PIN pad. */
        suspend fun login(
            insz: String,
            pin: String?,
        ): User = remember(gateway.call { engine -> engine.login(insz, pin) })

        /** Reads [staffSwitch] again; a failed read keeps what is known. */
        @Suppress("TooGenericExceptionCaught")
        suspend fun loadStaffSwitch() {
            try {
                mutableStaffSwitch.value = gateway.call { engine -> engine.getStaffSwitch() }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Timber.d(e, "Staff switch not read")
            }
        }

        /** Turns the option on or off (managers only); a refusal propagates. */
        suspend fun setStaffSwitch(enabled: Boolean) {
            mutableStaffSwitch.value = gateway.call { engine -> engine.setStaffSwitch(enabled) }
        }

        /**
         * One tap on the name of [insz]: the engine registers the order on screen in the name of the operator who
         * leaves, then opens the session of [insz]. A refusal propagates and the session stays as it was.
         */
        suspend fun switchUser(insz: String): User = remember(gateway.call { engine -> engine.switchUser(insz) })

        /** First login with a PIN chosen now (a manager must have one). */
        suspend fun loginWithNewPin(
            insz: String,
            pin: String,
        ): User = remember(gateway.call { engine -> engine.loginWithNewPin(insz, pin) })

        /**
         * Locks the screen through the engine: it registers the open order (it needs the open session to sign the
         * P), ends the session and keeps the operator on shift. A failed order registration comes back in the
         * outcome and never blocks the lock; any other failure clears the user and tries a logout.
         */
        @Suppress("TooGenericExceptionCaught")
        suspend fun lock(): LockOutcome {
            locking.set(true)
            try {
                val outcome = gateway.call { engine -> engine.lockSession() }
                forget()
                return outcome
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Timber.w(e, "Lock failed, logging out")
                forget()
                try {
                    gateway.call { engine -> engine.logout() }
                } catch (cause: CancellationException) {
                    throw cause
                } catch (cause: Exception) {
                    // The next login replaces the session anyway.
                    Timber.d(cause, "Logout after a failed lock failed")
                }
                return LockOutcome(orderError = null)
            } finally {
                locking.set(false)
            }
        }

        /**
         * Ends the shift of [insz] from the login screen: the engine checks the PIN (a refusal is thrown for the PIN
         * pad), signs the clock-out and always ends the session. The user is cleared whatever the result says.
         */
        suspend fun endShift(
            insz: String,
            pin: String?,
        ): EndShiftResult {
            val result = gateway.call { engine -> engine.endShift(insz, pin) }
            forget()
            return result
        }

        /**
         * Signs the clock-out (S event) of the logged-in operator themselves, for the "Fin de service" of the header
         * menu (UX audit L1): the open session proves who they are, so no PIN is asked again. The session is kept;
         * the caller locks it afterwards. A refusal propagates.
         */
        suspend fun workOutSelf(): EndShiftResult {
            val insz = checkNotNull(mutableUser.value?.insz) { "Not logged in" }
            return gateway.call { engine -> engine.workOut(insz) }
        }

        /**
         * The operator who was logged in when the till last locked for inactivity, once (T6, `takeLockedOrder` of
         * `auth.ts`): the login screen reopens their order only when the same person is back. Any login takes it,
         * so a later lock never brings back an old order.
         */
        fun takeIdleLockedUser(): String? = idleLockedUser.getAndSet(null)

        /** Ends the session; the user is cleared even when the engine refuses. */
        suspend fun logout() {
            try {
                gateway.call { engine -> engine.logout() }
            } finally {
                forget()
            }
        }

        private fun onSessionLocked(locked: SessionLocked) {
            mutableIdleWarning.value = null
            if (locking.get() || mutableUser.value == null) return
            idleLockedUser.set(if (locked.reason == LockReason.IDLE) mutableUser.value?.insz else null)
            forget()
            mutableIdleLockedMin.value = idleLockedMinutes(locked.reason, locked.idleAfterMs)
            mutableLocked.tryEmit(locked)
        }

        /**
         * Events were missed ([PosEvent.Resync]): a lock or a badge login may be among them, so the session is read
         * from the engine again. No session there: the user is forgotten and [sessionLost] tells the shell. Another
         * operator there: they are kept. A failed read keeps what is known (the next event will tell).
         */
        @Suppress("TooGenericExceptionCaught")
        private suspend fun reconcile() {
            if (locking.get()) return
            val engineUser =
                try {
                    gateway.call { engine -> engine.getCurrentUser() }
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    Timber.d(e, "Session not read again after a resync")
                    return
                }
            val known = mutableUser.value
            when {
                engineUser == null && known != null -> {
                    forget()
                    mutableLost.tryEmit(Unit)
                }
                engineUser != null && engineUser != known -> remember(engineUser)
            }
        }

        private fun onIdleWarning(warning: IdleLockWarning) {
            val left = warning.lockInMs
            mutableIdleWarning.value =
                if (left == null || mutableUser.value == null) null else IdleWarning(left, warningSequence.incrementAndGet())
        }

        /** Keeps [user] as the logged-in operator; a badge login (the engine already opened the session) calls this. */
        internal fun remember(user: User): User {
            mutableUser.value = user
            mutableIdleLockedMin.value = null
            mutableIdleWarning.value = null
            mutableManager.value = user.role == UserRole.ADMIN
            mutablePayment.value = user.role == UserRole.ADMIN || user.role == UserRole.CASHIER
            return user
        }

        private fun forget() {
            mutableIdleWarning.value = null
            mutableUser.value = null
            mutableManager.value = false
            mutablePayment.value = false
        }

        private companion object {
            const val EVENT_BUFFER = 8
        }
    }
