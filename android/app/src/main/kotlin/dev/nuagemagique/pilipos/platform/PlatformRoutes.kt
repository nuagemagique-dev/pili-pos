package dev.nuagemagique.pilipos.platform

import androidx.compose.foundation.layout.Box
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.navigation.NavGraphBuilder
import androidx.navigation.compose.composable
import dev.nuagemagique.pilipos.nav.AppNavigator
import dev.nuagemagique.pilipos.nav.FeatureEntry
import dev.nuagemagique.pilipos.platform.about.AboutScreen
import dev.nuagemagique.pilipos.platform.export.ExportScreen
import dev.nuagemagique.pilipos.platform.kiosk.KioskExitScreen
import dev.nuagemagique.pilipos.platform.support.SupportScreen
import dev.nuagemagique.pilipos.platform.update.UpdateScreen
import dev.nuagemagique.pilipos.ui.text.PosUiRoot
import javax.inject.Inject

/** Route constants of the platform lane (P6). */
object PlatformRoutes {
    /** The about screen (version, device identity). */
    const val ABOUT = "platform/about"

    /** The SPF export screen (manager only). */
    const val EXPORT = "platform/export"

    /** The updater screen (manager only). */
    const val UPDATE = "platform/update"

    /** The exit kiosk mode screen (manager only). */
    const val KIOSK_EXIT = "platform/kiosk"

    /** The remote support screen (manager only). */
    const val SUPPORT = "platform/support"
}

private const val LEGACY_PLACEHOLDER_TAG = "placeholder_platform"

/**
 * Navigation entry of the platform lane: the About, the SPF export, the update, the exit kiosk and the remote support
 * screens. Each one is drawn inside [PosUiRoot] (the support screen does it itself): the texts follow the language of
 * the till, not the one of Android, and the dialogs find their captions.
 */
internal class PlatformEntry
    @Inject
    constructor() : FeatureEntry {
        override val area: String = "platform"
        override val routes: List<String> =
            listOf(PlatformRoutes.ABOUT, PlatformRoutes.EXPORT, PlatformRoutes.UPDATE, PlatformRoutes.KIOSK_EXIT, PlatformRoutes.SUPPORT)

        override fun register(
            builder: NavGraphBuilder,
            navigator: AppNavigator,
        ) {
            builder.composable(PlatformRoutes.ABOUT) {
                // The outer tag is the one the nav-level FeatureEntriesTest still looks for ("placeholder_platform");
                // it goes away with that test's update at integration.
                Box(Modifier.testTag(LEGACY_PLACEHOLDER_TAG)) { PosUiRoot { AboutScreen(onBack = navigator::back) } }
            }
            builder.composable(PlatformRoutes.EXPORT) { PosUiRoot { ExportScreen(onBack = navigator::back) } }
            builder.composable(PlatformRoutes.UPDATE) { PosUiRoot { UpdateScreen(onBack = navigator::back) } }
            builder.composable(PlatformRoutes.KIOSK_EXIT) { PosUiRoot { KioskExitScreen(onBack = navigator::back) } }
            builder.composable(PlatformRoutes.SUPPORT) { SupportScreen(onBack = navigator::back) }
        }
    }
