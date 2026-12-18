package dev.nuagemagique.pilipos.nav

import androidx.navigation.NavGraphBuilder

/**
 * One feature's contribution to the navigation graph.
 *
 * A feature binds its entry into the Hilt set with `@Binds @IntoSet` in its own module, so adding a screen
 * never edits a shared file. [NavRegistry] validates the whole set at construction.
 */
interface FeatureEntry {
    /** Short lowercase name of the feature, used in validation messages and to sort entries. */
    val area: String

    /** Every route pattern [register] adds to the graph (for example `order/{orderId}`), used for validation. */
    val routes: List<String>

    /**
     * The patterns of [routes] that are workspaces: the staff screens the header moves between (Tables, an order, the
     * checkout, the online orders, the reports, the settings). Opening one drops every screen above the home
     * ([NavContract.HOME_ROUTE]) first, so the back stack holds the home and at most one workspace and no stale
     * screen or view model piles up (review P36). Sub-screens (the menu editor, About) are not workspaces: they open
     * above their parent and go back to it. Empty by default.
     */
    val workspaceRoutes: List<String> get() = emptyList()

    /** Adds the feature's destinations to [builder]; [navigator] moves between screens. */
    fun register(
        builder: NavGraphBuilder,
        navigator: AppNavigator,
    )
}
