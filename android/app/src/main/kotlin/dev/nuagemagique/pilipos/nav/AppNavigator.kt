package dev.nuagemagique.pilipos.nav

import androidx.navigation.NavHostController

/** What a screen may ask of the navigation, without seeing the controller. */
interface AppNavigator {
    /** Opens [route] on top of the current screen. */
    fun navigate(route: String)

    /** Goes back one screen. */
    fun back()

    /** Returns to the login screen and drops everything above it. */
    fun toLogin()

    /** Opens [route] as the only screen of the back stack. */
    fun replaceAll(route: String)
}

/**
 * [AppNavigator] backed by a Compose [NavHostController].
 *
 * A route matching one of [workspaces] (route patterns, see [FeatureEntry.workspaceRoutes]) does not pile up on the
 * back stack (review P36): everything above [NavContract.HOME_ROUTE] is dropped first, and the home itself is
 * reused rather than opened twice. Without the home on the stack the workspace becomes the only screen. Any other
 * route opens on top of the current screen.
 */
class NavControllerNavigator(
    private val navController: NavHostController,
    private val workspaces: Set<String> = emptySet(),
) : AppNavigator {
    override fun navigate(route: String) {
        if (workspaces.none { routeMatches(it, route) }) {
            navController.navigate(route)
            return
        }
        val home = NavContract.HOME_ROUTE
        // getBackStackEntry throws when the route is not on the back stack.
        val homeOnStack = runCatching { navController.getBackStackEntry(home) }.isSuccess
        navController.navigate(route) {
            if (homeOnStack) {
                popUpTo(home)
            } else {
                popUpTo(navController.graph.id) { inclusive = true }
            }
            launchSingleTop = route == home
        }
    }

    override fun back() {
        navController.popBackStack()
    }

    override fun toLogin() {
        relaunchStart(NavContract.START_ROUTE)
    }

    override fun replaceAll(route: String) {
        relaunchStart(route)
    }

    /**
     * Pops the whole graph (so it works even when the start destination is no longer on the back stack)
     * and opens [route] single-top: exactly one entry remains.
     */
    private fun relaunchStart(route: String) {
        navController.navigate(route) {
            popUpTo(navController.graph.id) { inclusive = true }
            launchSingleTop = true
        }
    }
}

/**
 * True when the concrete [route] (`order/42`, `checkout/7?online=true`) is an instance of the route [pattern]
 * (`order/{orderId}`, `checkout/{orderId}?online={online}`): the same path segments, a `{argument}` segment
 * matching any non-empty one. The query part is optional and not compared.
 */
internal fun routeMatches(
    pattern: String,
    route: String,
): Boolean {
    val expected = pattern.substringBefore('?').split('/')
    val actual = route.substringBefore('?').split('/')
    return expected.size == actual.size &&
        expected.zip(actual).all { (want, got) ->
            if (want.startsWith('{') && want.endsWith('}')) got.isNotEmpty() else want == got
        }
}
