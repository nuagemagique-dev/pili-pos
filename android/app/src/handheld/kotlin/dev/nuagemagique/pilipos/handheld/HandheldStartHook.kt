package dev.nuagemagique.pilipos.handheld

import android.app.Application
import dev.nuagemagique.pilipos.di.AppLifecycleHook
import dev.nuagemagique.pilipos.di.ApplicationScope
import dev.nuagemagique.pilipos.engine.EngineGateway
import dev.nuagemagique.pilipos.engine.EngineState
import dev.nuagemagique.pilipos.engine.logKind
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch
import timber.log.Timber
import javax.inject.Inject

/** Pause before the server start is tried again, and how often it is tried after one engine start. */
internal const val HANDHELD_START_RETRY_MS: Long = 30_000L
internal const val HANDHELD_START_TRIES: Int = 5

/**
 * Starts the handheld server each time the engine becomes ready, when a manager left the switch on. It only watches
 * the engine state from the application scope, so neither the engine holder nor its service knows about it. A failure
 * never touches the till: it is logged and tried again a few times.
 */
internal class HandheldStartHook
    @Inject
    constructor(
        private val gateway: EngineGateway,
        private val admins: HandheldAdmins,
        @ApplicationScope private val scope: CoroutineScope,
    ) : AppLifecycleHook {
        override val order: Int = START_ORDER

        override fun onApplicationCreated(app: Application) {
            scope.launch {
                gateway.state.collectLatest { state ->
                    when (state) {
                        is EngineState.Ready -> start()
                        is EngineState.Closed, is EngineState.Fatal -> admins.release()
                        EngineState.Opening -> Unit
                    }
                }
            }
        }

        private suspend fun start() {
            repeat(HANDHELD_START_TRIES) { attempt ->
                if (attempt > 0) delay(HANDHELD_START_RETRY_MS)
                if (tryStart()) return
            }
        }

        @Suppress("TooGenericExceptionCaught")
        private suspend fun tryStart(): Boolean =
            try {
                val status = admins.call { it.startIfEnabled() }
                // On but not listening: the network is not up yet, or the port was taken.
                !status.enabled || status.listening != null
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Timber.w("Handheld server not started: %s", logKind(e))
                false
            }

        private companion object {
            const val START_ORDER = 500
        }
    }
