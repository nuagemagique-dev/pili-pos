package dev.nuagemagique.pilipos.handheld

import dev.nuagemagique.pilipos.engine.EngineGateway
import dev.nuagemagique.pilipos.engine.HandheldAdminFactory
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import uniffi.pos_ffi.Disposable
import uniffi.pos_ffi.HandheldAdminInterface
import uniffi.pos_ffi.PosEngineInterface
import javax.inject.Inject
import javax.inject.Singleton

/**
 * The one handheld administration object of the running engine. It holds the server, so every caller shares it: the
 * start hook and the page. Calls go through [EngineGateway], with its rules (I/O dispatcher, refusals, panics).
 */
@Singleton
class HandheldAdmins
    @Inject
    constructor(
        private val gateway: EngineGateway,
        private val factory: HandheldAdminFactory,
    ) {
        private val lock = Mutex()
        private var owner: PosEngineInterface? = null
        private var admin: HandheldAdminInterface? = null

        /** Runs [block] against the administration of the ready engine. */
        suspend fun <T> call(block: suspend (HandheldAdminInterface) -> T): T = gateway.call { engine -> block(adminOf(engine)) }

        /** Lets the object go once its engine is closed. */
        suspend fun release() {
            lock.withLock {
                (admin as? Disposable)?.destroy()
                admin = null
                owner = null
            }
        }

        private suspend fun adminOf(engine: PosEngineInterface): HandheldAdminInterface =
            lock.withLock {
                val known = admin
                if (known != null && owner === engine) {
                    known
                } else {
                    (known as? Disposable)?.destroy()
                    factory.create(engine).also {
                        admin = it
                        owner = engine
                    }
                }
            }
    }
