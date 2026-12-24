package dev.nuagemagique.pilipos.handheld

import androidx.activity.ComponentActivity
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import dagger.hilt.android.testing.HiltAndroidRule
import dagger.hilt.android.testing.HiltAndroidTest
import dagger.hilt.android.testing.HiltTestApplication
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.di.AppLifecycleHook
import dev.nuagemagique.pilipos.nav.AppNavHost
import dev.nuagemagique.pilipos.nav.AppNavigator
import dev.nuagemagique.pilipos.nav.NavRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import javax.inject.Inject

/** What a handheld build adds to the graph; it stands in for the counts of `FeatureEntriesTest` in this build. */
@HiltAndroidTest
@RunWith(RobolectricTestRunner::class)
@Config(application = HiltTestApplication::class)
class HandheldNavigationTest {
    private val hiltRule = HiltAndroidRule(this)
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val chain: RuleChain = RuleChain.outerRule(hiltRule).around(compose)

    @Inject
    lateinit var registry: NavRegistry

    @Inject
    lateinit var hooks: Set<@JvmSuppressWildcards AppLifecycleHook>

    private lateinit var navigator: AppNavigator

    @Test
    fun oneEntryAndOneManagersRowAreAdded() {
        hiltRule.inject()
        assertEquals(11, registry.entries.size)
        assertEquals(listOf(HandheldRoutes.HANDHELDS), registry.entries.single { it.area == "handheld" }.routes)
        val row = registry.settingsEntries.single { it.id == "handheld.settings" }
        assertEquals(HandheldRoutes.HANDHELDS, row.route)
        assertEquals(R.string.hht_title, row.titleRes)
        assertTrue(row.managerOnly)
    }

    @Test
    fun theServerStartIsAHookOfTheApplication() {
        hiltRule.inject()
        assertEquals(1, hooks.filterIsInstance<HandheldStartHook>().size)
    }

    @Test
    fun theRouteOpensThePageAndANobodySeesNothingOfIt() {
        hiltRule.inject()
        compose.setContent { AppNavHost(registry, onNavigator = { navigator = it }) }
        compose.waitForIdle()
        compose.runOnUiThread { navigator.navigate(HandheldRoutes.HANDHELDS) }
        compose.onNodeWithTag("handheld_root").assertIsDisplayed()
        compose.onNodeWithTag("handheld_managers_only").assertIsDisplayed()
    }
}
