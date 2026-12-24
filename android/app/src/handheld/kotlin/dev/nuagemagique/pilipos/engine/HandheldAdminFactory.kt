package dev.nuagemagique.pilipos.engine

import uniffi.pos_ffi.HandheldAdmin
import uniffi.pos_ffi.HandheldAdminInterface
import uniffi.pos_ffi.PosEngine
import uniffi.pos_ffi.PosEngineInterface
import javax.inject.Inject
import javax.inject.Singleton

/** Makes the handheld administration of an open engine; behind an interface so that JVM tests load no library. */
fun interface HandheldAdminFactory {
    /** The administration of [engine]. */
    fun create(engine: PosEngineInterface): HandheldAdminInterface
}

/** [HandheldAdminFactory] backed by the generated UniFFI bindings. */
@Singleton
class UniffiHandheldAdminFactory
    @Inject
    constructor() : HandheldAdminFactory {
        override fun create(engine: PosEngineInterface): HandheldAdminInterface = HandheldAdmin(engine as PosEngine)
    }
