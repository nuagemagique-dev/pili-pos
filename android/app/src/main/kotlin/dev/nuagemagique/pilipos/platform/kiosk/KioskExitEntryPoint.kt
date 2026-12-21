package dev.nuagemagique.pilipos.platform.kiosk

import dagger.hilt.EntryPoint
import dagger.hilt.InstallIn
import dagger.hilt.components.SingletonComponent

/** Gives [KioskExitScreen] its collaborator from the Hilt graph. */
@EntryPoint
@InstallIn(SingletonComponent::class)
internal interface KioskExitEntryPoint {
    fun kioskExit(): KioskExit
}
