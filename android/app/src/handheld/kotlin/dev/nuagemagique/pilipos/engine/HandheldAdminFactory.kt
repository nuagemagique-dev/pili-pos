package dev.nuagemagique.pilipos.engine

import uniffi.pos_ffi.HandheldAdminInterface
import uniffi.pos_ffi.PosEngine
import uniffi.pos_ffi.PosEngineInterface
import javax.inject.Inject
import javax.inject.Singleton
import uniffi.pos_ffi.handheldAdmin as ffiHandheldAdmin

/** Makes the handheld administration of an open engine; behind an interface so that JVM tests load no library. */
fun interface HandheldAdminFactory {
    /** The administration of [engine]. It holds the server: one per engine, a second one cannot open the port. */
    suspend fun create(engine: PosEngineInterface): HandheldAdminInterface
}

/** [HandheldAdminFactory] backed by the generated UniFFI bindings. */
@Singleton
class UniffiHandheldAdminFactory
    @Inject
    constructor() : HandheldAdminFactory {
        override suspend fun create(engine: PosEngineInterface): HandheldAdminInterface = ffiHandheldAdmin(engine as PosEngine)
    }
