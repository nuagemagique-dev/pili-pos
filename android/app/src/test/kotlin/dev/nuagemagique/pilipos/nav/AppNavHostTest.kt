package dev.nuagemagique.pilipos.nav

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.navigation.NavGraph
import androidx.navigation.NavGraphBuilder
import androidx.navigation.NavHostController
import androidx.navigation.NavType
import androidx.navigation.compose.composable
import androidx.navigation.compose.rememberNavController
import androidx.navigation.navArgument
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class AppNavHostTest {
    @get:Rule
    val compose = createComposeRule()

    private lateinit var navigator: AppNavigator
    private lateinit var controller: NavHostController

    private val orderEntry =
        object : FeatureEntry {
            override val area = "order"
            override val routes = listOf("order/{orderId}")

            override fun register(
                builder: NavGraphBuilder,
                navigator: AppNavigator,
            ) {
                builder.composable("order/{orderId}", listOf(navArgument("orderId") { type = NavType.LongType })) {
                    PlaceholderScreen("order", "order/" + it.arguments?.getLong("orderId"))
                }
            }
        }

    /** The order route as a workspace, with a checkout workspace and a sub-screen beside it. */
    private val workspaceOrderEntry =
        object : FeatureEntry by orderEntry {
            override val workspaceRoutes = listOf("order/{orderId}")
        }

    private fun showWorkspaces() {
        val registry =
            registryOf(
                setOf(
                    FakeEntry("login", "login"),
                    FakeEntry("tables", listOf("tables"), workspace = true),
                    FakeEntry("checkout", listOf("checkout/{orderId}"), workspace = true),
                    FakeEntry("about", "platform/about"),
                    workspaceOrderEntry,
                ),
            )
        compose.setContent {
            controller = rememberNavController()
            AppNavHost(registry, controller, onNavigator = { navigator = it })
        }
        compose.waitForIdle()
    }

    private fun show(isLoggedIn: () -> Boolean = { true }) {
        val registry =
            registryOf(setOf(FakeEntry("login", "login"), FakeEntry("tables", "tables"), orderEntry))
        compose.setContent {
            controller = rememberNavController()
            AppNavHost(registry, controller, onNavigator = { navigator = it }, isLoggedIn = isLoggedIn)
        }
        compose.waitForIdle()
    }

    private fun loginEntries(): Int = controller.currentBackStack.value.count { it.destination.route == "login" }

    @Test
    fun startsOnLogin() {
        show()
        compose.onNodeWithTag("placeholder_login").assertIsDisplayed()
        compose.onNodeWithText("login").assertIsDisplayed()
    }

    @Test
    fun navigatesToTablesAndBack() {
        show()
        compose.runOnUiThread { navigator.navigate("tables") }
        compose.onNodeWithTag("placeholder_tables").assertIsDisplayed()
        compose.runOnUiThread { navigator.back() }
        compose.onNodeWithTag("placeholder_login").assertIsDisplayed()
    }

    @Test
    fun navigatesToOrderWithTheArgument() {
        show()
        compose.runOnUiThread { navigator.navigate("order/42") }
        compose.onNodeWithTag("placeholder_order").assertIsDisplayed()
        compose.onNodeWithText("order/42").assertIsDisplayed()
    }

    @Test
    fun toLoginLeavesASingleLoginEntry() {
        show()
        compose.runOnUiThread { navigator.navigate("tables") }
        compose.runOnUiThread { navigator.navigate("order/7") }
        compose.runOnUiThread { navigator.toLogin() }
        compose.onNodeWithTag("placeholder_login").assertIsDisplayed()
        assertEquals(1, loginEntries())
        assertEquals(0, controller.currentBackStack.value.count { it.destination.route == "tables" })
    }

    @Test
    fun replaceAllKeepsOnlyTheNewScreen() {
        show()
        compose.runOnUiThread { navigator.navigate("tables") }
        compose.runOnUiThread { navigator.replaceAll("order/9") }
        compose.onNodeWithTag("placeholder_order").assertIsDisplayed()
        assertEquals(0, loginEntries())
        assertEquals(0, controller.currentBackStack.value.count { it.destination.route == "tables" })
    }

    private fun nonGraphRoutes(): List<String?> =
        controller.currentBackStack.value
            .filter { it.destination !is NavGraph }
            .map { it.destination.route }

    @Test
    fun toLoginClearsTheStackEvenWhenLoginWasReplaced() {
        show()
        compose.runOnUiThread { navigator.replaceAll("tables") }
        compose.runOnUiThread { navigator.navigate("order/7") }
        compose.runOnUiThread { navigator.toLogin() }
        compose.onNodeWithTag("placeholder_login").assertIsDisplayed()
        assertEquals(listOf<String?>("login"), nonGraphRoutes())
    }

    @Test
    fun replaceAllTwiceLeavesASingleEntry() {
        show()
        compose.runOnUiThread { navigator.replaceAll("tables") }
        compose.runOnUiThread { navigator.navigate("order/7") }
        compose.runOnUiThread { navigator.replaceAll("order/9") }
        compose.onNodeWithTag("placeholder_order").assertIsDisplayed()
        assertEquals(listOf<String?>("order/{orderId}"), nonGraphRoutes())
    }

    @Test
    fun theNavigatorIsCreatedOncePerController() {
        show()
        val first = navigator
        compose.runOnUiThread { navigator.navigate("tables") }
        compose.waitForIdle()
        assertEquals(first, navigator)
    }

    @Test
    fun aSaleLoopKeepsTablesAndOneWorkspaceOnTheStack() {
        showWorkspaces()
        compose.runOnUiThread { navigator.replaceAll("tables") }
        repeat(3) { sale ->
            compose.runOnUiThread { navigator.navigate("order/$sale") }
            compose.runOnUiThread { navigator.navigate("checkout/$sale") }
            compose.runOnUiThread { navigator.navigate("order/$sale") }
            compose.runOnUiThread { navigator.navigate("checkout/$sale") }
            compose.runOnUiThread { navigator.navigate("tables") }
            compose.waitForIdle()
            assertEquals(listOf<String?>("tables"), nonGraphRoutes())
        }
        compose.runOnUiThread { navigator.navigate("order/9") }
        compose.onNodeWithText("order/9").assertIsDisplayed()
        assertEquals(listOf<String?>("tables", "order/{orderId}"), nonGraphRoutes())
    }

    @Test
    fun aWorkspaceWithoutTablesUnderneathBecomesTheOnlyScreen() {
        showWorkspaces()
        compose.runOnUiThread { navigator.navigate("order/4") }
        compose.onNodeWithText("order/4").assertIsDisplayed()
        assertEquals(listOf<String?>("order/{orderId}"), nonGraphRoutes())
    }

    @Test
    fun aSubScreenOpensAboveItsParentAndGoesBackToIt() {
        showWorkspaces()
        compose.runOnUiThread { navigator.replaceAll("tables") }
        compose.runOnUiThread { navigator.navigate("platform/about") }
        assertEquals(listOf<String?>("tables", "platform/about"), nonGraphRoutes())
        compose.runOnUiThread { navigator.back() }
        compose.onNodeWithTag("placeholder_tables").assertIsDisplayed()
    }

    @Test
    fun aScreenShownWithNoSessionGoesToLogin() {
        // Review P-and-7: a back stack restored after the process died shows an order with no engine session.
        var loggedIn = false
        show { loggedIn }
        compose.runOnUiThread { navigator.navigate("order/42") }
        compose.waitForIdle()
        compose.onNodeWithTag("placeholder_login").assertIsDisplayed()
        assertEquals(listOf<String?>("login"), nonGraphRoutes())

        loggedIn = true
        compose.runOnUiThread { navigator.replaceAll("tables") }
        compose.waitForIdle()
        compose.onNodeWithTag("placeholder_tables").assertIsDisplayed()
    }

    @Test
    fun onlyTheLoginScreenNeedsNoSession() {
        assertTrue(needsLogin("order/{orderId}", loggedIn = false))
        assertTrue(needsLogin("tables", loggedIn = false))
        assertFalse(needsLogin(NavContract.START_ROUTE, loggedIn = false))
        assertFalse(needsLogin("tables", loggedIn = true))
        assertFalse(needsLogin(null, loggedIn = false))
    }

    @Test
    fun routesMatchTheirPatterns() {
        assertTrue(routeMatches("order/{orderId}", "order/42"))
        assertTrue(routeMatches("checkout/{orderId}?online={online}&card={card}", "checkout/7"))
        assertTrue(routeMatches("checkout/{orderId}?online={online}&card={card}", "checkout/7?online=true&card=false"))
        assertTrue(routeMatches("settings", "settings"))
        assertFalse(routeMatches("settings", "settings/menu"))
        assertFalse(routeMatches("order/{orderId}", "order"))
        assertFalse(routeMatches("order/{orderId}", "orders/1"))
        assertFalse(routeMatches("tables", "platform/about"))
    }
}
