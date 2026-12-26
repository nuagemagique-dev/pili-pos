package dev.nuagemagique.pilipos.platform.kiosk

import dagger.hilt.EntryPoint
import dagger.hilt.InstallIn
import dagger.hilt.components.SingletonComponent
import dev.nuagemagique.pilipos.ui.feedback.ErrorPresenter
import dev.nuagemagique.pilipos.ui.state.PosSettingsStore

/** Gives [KioskExitScreen] its collaborators from the Hilt graph. */
@EntryPoint
@InstallIn(SingletonComponent::class)
internal interface KioskExitEntryPoint {
    fun kioskExit(): KioskExit

    fun settings(): PosSettingsStore

    fun errors(): ErrorPresenter
}
