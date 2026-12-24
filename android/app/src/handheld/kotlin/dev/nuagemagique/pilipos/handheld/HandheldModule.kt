package dev.nuagemagique.pilipos.handheld

import dagger.Binds
import dagger.Module
import dagger.Provides
import dagger.hilt.InstallIn
import dagger.hilt.components.SingletonComponent
import dagger.multibindings.IntoSet
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.di.AppLifecycleHook
import dev.nuagemagique.pilipos.engine.HandheldAdminFactory
import dev.nuagemagique.pilipos.engine.UniffiHandheldAdminFactory
import dev.nuagemagique.pilipos.nav.FeatureEntry
import dev.nuagemagique.pilipos.nav.SettingsEntry

/**
 * Everything a handheld build adds to the graph: the page, its settings row and the start of the server. The module
 * is compiled with `-PpiliHandheld=true` only, so the certified build has none of it.
 */
@Module
@InstallIn(SingletonComponent::class)
internal abstract class HandheldModule {
    @Binds
    @IntoSet
    abstract fun bindHandheldEntry(entry: HandheldEntry): FeatureEntry

    @Binds
    @IntoSet
    abstract fun bindHandheldStart(hook: HandheldStartHook): AppLifecycleHook

    @Binds
    abstract fun bindHandheldAdminFactory(factory: UniffiHandheldAdminFactory): HandheldAdminFactory

    companion object {
        /** Settings row id of the page. */
        const val HANDHELD_SETTINGS_ID = "handheld.settings"

        /** Sort key of the row: after the menu editor, before the nightly export. */
        const val HANDHELD_SETTINGS_ORDER = 200

        @Provides
        @IntoSet
        fun provideHandheldSettings(): SettingsEntry =
            SettingsEntry(
                id = HANDHELD_SETTINGS_ID,
                titleRes = R.string.hht_title,
                route = HandheldRoutes.HANDHELDS,
                order = HANDHELD_SETTINGS_ORDER,
                managerOnly = true,
            )
    }
}
