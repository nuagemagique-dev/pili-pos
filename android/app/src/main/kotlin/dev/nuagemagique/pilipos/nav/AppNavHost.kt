package dev.nuagemagique.pilipos.nav

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.navigation.NavHostController
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.rememberNavController

/**
 * The navigation host: every entry of [registry] adds its destinations, the graph starts on
 * [NavContract.START_ROUTE].
 *
 * @param onNavigator receives the [AppNavigator] of [navController] (created once per controller), so the
 *   shell can navigate from outside the graph
 * @param isLoggedIn whether the engine has a session now, read at each screen change: a screen other than the
 *   login shown with no session (a back stack restored after the process died, review P-and-7) goes to login
 */
@Composable
fun AppNavHost(
    registry: NavRegistry,
    navController: NavHostController = rememberNavController(),
    onNavigator: (AppNavigator) -> Unit = {},
    isLoggedIn: () -> Boolean = { true },
) {
    val navigator = remember(navController) { NavControllerNavigator(navController, registry.workspaceRoutes) }
    val currentOnNavigator by rememberUpdatedState(onNavigator)
    LaunchedEffect(navigator) { currentOnNavigator(navigator) }
    val currentIsLoggedIn by rememberUpdatedState(isLoggedIn)
    LaunchedEffect(navController, navigator) {
        navController.currentBackStackEntryFlow.collect { entry ->
            if (needsLogin(entry.destination.route, currentIsLoggedIn())) navigator.toLogin()
        }
    }
    NavHost(navController = navController, startDestination = NavContract.START_ROUTE) {
        registry.entries.forEach { it.register(this, navigator) }
    }
}

/** True when [route] is shown with no session: every screen but the login one needs a logged-in operator. */
internal fun needsLogin(
    route: String?,
    loggedIn: Boolean,
): Boolean = !loggedIn && route != null && route != NavContract.START_ROUTE
