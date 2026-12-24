package dev.nuagemagique.pilipos.handheld

import androidx.navigation.NavGraphBuilder
import androidx.navigation.compose.composable
import dev.nuagemagique.pilipos.nav.AppNavigator
import dev.nuagemagique.pilipos.nav.FeatureEntry
import javax.inject.Inject

/** Navigation entry of the waiter handhelds page. */
internal class HandheldEntry
    @Inject
    constructor() : FeatureEntry {
        override val area: String = "handheld"
        override val routes: List<String> = listOf(HandheldRoutes.HANDHELDS)

        override fun register(
            builder: NavGraphBuilder,
            navigator: AppNavigator,
        ) {
            builder.composable(HandheldRoutes.HANDHELDS) { HandheldRoute(navigator) }
        }
    }
