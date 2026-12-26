package dev.nuagemagique.pilipos.platform.support

import android.app.Application
import dev.nuagemagique.pilipos.di.AppLifecycleHook
import dev.nuagemagique.pilipos.di.ApplicationScope
import dev.nuagemagique.pilipos.di.IoDispatcher
import dev.nuagemagique.pilipos.engine.EngineGateway
import dev.nuagemagique.pilipos.platform.audit.PlatformAudit
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import timber.log.Timber
import javax.inject.Inject
import javax.inject.Singleton

/**
 * A running remote support session.
 *
 * @property startedBy name of the manager who started it
 * @property startedAt RFC 3339, UTC
 * @property canControl the technician can act on the screen, not only see it
 */
data class SupportSession(
    val startedBy: String?,
    val startedAt: String?,
    val canControl: Boolean,
)

/**
 * Remote support on Android: a manager starts it with their PIN, anyone may stop it, it lasts two hours at most.
 *
 * The engine owns those rules and the session (`commands/support.rs`); [SupportTool] opens and closes RustDesk. This
 * class keeps the two together: RustDesk is open only while the engine says that a session runs. When the app starts no
 * session can run (the engine keeps it in memory), so RustDesk is closed; while one runs the engine is asked every
 * [POLL_MILLIS], and an engine that does not answer ends the session.
 *
 * Audit rows, kind `support`: `started` (`control`), `start_failed` (`problem`), `stopped` (`reason`).
 */
@Singleton
@Suppress("TooManyFunctions")
class RemoteSupport
    @Inject
    constructor(
        private val gateway: EngineGateway,
        private val tool: SupportTool,
        private val audit: PlatformAudit,
        @ApplicationScope private val scope: CoroutineScope,
        @IoDispatcher private val ioDispatcher: CoroutineDispatcher,
    ) : AppLifecycleHook {
        override val order: Int = ORDER

        private val mutable = MutableStateFlow<SupportSession?>(null)

        /** The running session, or null. */
        val session: StateFlow<SupportSession?> = mutable.asStateFlow()

        private val lock = Mutex()
        private var follower: Job? = null

        override fun onApplicationCreated(app: Application) {
            scope.launch { closeLeftover() }
        }

        /** Closes RustDesk when no session runs: at every start of the app, and once Android has told it of a boot. */
        suspend fun closeLeftover() = withContext(ioDispatcher) { lock.withLock { if (mutable.value == null) tool.close() } }

        /** Before the till leaves the kiosk: ends the session and puts RustDesk away, since nothing could close it later. */
        suspend fun retire() =
            whole {
                if (mutable.value != null) end("kiosk exit")
                withContext(ioDispatcher) { tool.retire() }
            }

        /** Whether this till can start a session (RustDesk installed, kiosk on). */
        suspend fun isAvailable(): Boolean = withContext(ioDispatcher) { tool.isAvailable() }

        /**
         * Starts a session: the engine checks [insz] (the logged-in manager) and [pin], then RustDesk opens.
         * When it does not open the session is given up.
         */
        suspend fun start(
            insz: String,
            pin: String,
        ) = whole {
            val status = gateway.call { it.startRemoteSupport(insz, pin) }
            val control =
                try {
                    withContext(ioDispatcher) { tool.open() }
                } catch (e: SupportToolException) {
                    Timber.w(e, "remote support did not open")
                    audit.append(KIND, "start_failed", mapOf("problem" to e.problem.name.lowercase()))
                    end(null)
                    throw e
                }
            mutable.value = SupportSession(status.startedBy, status.startedAt, control)
            audit.append(KIND, "started", mapOf("control" to control.toString()))
            follower?.cancel()
            follower = scope.launch { follow() }
        }

        /** Shows RustDesk again, with its ID and password. */
        suspend fun show() {
            if (mutable.value != null) withContext(ioDispatcher) { tool.show() }
        }

        /** Ends the session. Anyone may: stopping is always safe. */
        suspend fun stop(reason: String = "stopped") = whole { if (mutable.value != null) end(reason) }

        /** One change at a time, carried through even when the screen that asked for it goes away. */
        private suspend fun whole(block: suspend () -> Unit) = withContext(NonCancellable) { lock.withLock { block() } }

        /** Ends the session when the engine did (time limit) or no longer answers. */
        private suspend fun follow() {
            while (true) {
                delay(POLL_MILLIS)
                if (!engineRuns()) break
            }
            // Cleared first: end() must not cancel the coroutine it runs in.
            follower = null
            stop("over")
        }

        private suspend fun engineRuns(): Boolean = quietly { gateway.call { it.remoteSupportRunning() } }?.running ?: false

        private suspend fun end(reason: String?) {
            follower?.cancel()
            follower = null
            withContext(ioDispatcher) { tool.close() }
            quietly { gateway.call { it.stopRemoteSupport() } }
            mutable.value = null
            if (reason != null) audit.append(KIND, "stopped", mapOf("reason" to reason))
        }

        @Suppress("TooGenericExceptionCaught")
        private suspend fun <T> quietly(block: suspend () -> T): T? =
            try {
                block()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Timber.w(e, "remote support: the engine did not answer")
                null
            }

        companion object {
            /** Position among the lifecycle hooks: after the policies (100). */
            const val ORDER = 150

            /** Audit kind of every row written here. */
            const val KIND = "support"

            /** How often the engine is asked whether the session still runs. */
            const val POLL_MILLIS = 5_000L
        }
    }
