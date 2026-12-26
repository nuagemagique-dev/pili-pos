package dev.nuagemagique.pilipos.platform.support

import dagger.Binds
import dagger.Module
import dagger.hilt.EntryPoint
import dagger.hilt.InstallIn
import dagger.hilt.components.SingletonComponent
import dagger.multibindings.IntoSet
import dev.nuagemagique.pilipos.di.AppLifecycleHook
import dev.nuagemagique.pilipos.nav.ShellOverlay
import dev.nuagemagique.pilipos.ui.feedback.ErrorPresenter
import dev.nuagemagique.pilipos.ui.state.PosSettingsStore
import dev.nuagemagique.pilipos.ui.state.SessionStore

/** Binds the remote support: its tool, its start-up hook and its banner. */
@Module
@InstallIn(SingletonComponent::class)
internal abstract class SupportModule {
    @Binds
    abstract fun bindSupportTool(tool: RustDeskTool): SupportTool

    @Binds
    @IntoSet
    abstract fun bindRemoteSupport(support: RemoteSupport): AppLifecycleHook

    @Binds
    @IntoSet
    abstract fun bindSupportBanner(banner: SupportBannerOverlay): ShellOverlay
}

/** Gives [SupportScreen] its collaborators from the Hilt graph. */
@EntryPoint
@InstallIn(SingletonComponent::class)
internal interface SupportEntryPoint {
    fun remoteSupport(): RemoteSupport

    fun session(): SessionStore

    fun settings(): PosSettingsStore

    fun errors(): ErrorPresenter
}
