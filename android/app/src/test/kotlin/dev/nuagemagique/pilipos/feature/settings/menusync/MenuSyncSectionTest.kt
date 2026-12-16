package dev.nuagemagique.pilipos.feature.settings.menusync

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import dev.nuagemagique.pilipos.ui.text.ProvideUiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The menu sync panel as `ui/e2e/menu-sync.spec.ts` checks the Vue one. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
class MenuSyncSectionTest {
    @get:Rule
    val compose = createComposeRule()

    private val catalog = I18nTestSupport.catalog()
    private val calls = mutableListOf<String>()
    private val callbacks = MenuSyncCallbacks(onSyncNow = { calls += "sync" }, onRetry = { calls += "retry" })

    private fun text(
        key: String,
        vars: Map<String, Any> = emptyMap(),
    ): String = catalog.text(key, AppLanguage.FR, vars)

    private fun show(state: MenuSyncUiState) {
        compose.mainClock.autoAdvance = false
        compose.setContent {
            PiliTheme {
                ProvideUiText(AppLanguage.FR, catalog) {
                    Column(Modifier.verticalScroll(rememberScrollState())) { MenuSyncSection(state, callbacks) }
                }
            }
        }
        compose.mainClock.advanceTimeByFrame()
    }

    /** The node tagged [tag] holds a text with [part] (its texts are children, not merged). */
    private fun has(
        tag: String,
        part: String,
    ) {
        compose.onNode(hasTestTag(tag) and hasAnyDescendant(hasText(part, substring = true))).assertExists()
    }

    private fun loaded(
        status: uniffi.pos_ffi.CatalogSyncStatus = syncStatus(),
        errorText: String? = null,
        syncing: Boolean = false,
    ) = MenuSyncUiState(status = status, isManager = true, errorText = errorText, syncing = syncing)

    @Test
    fun theLoadingRowShowsBeforeTheStatus() {
        show(MenuSyncUiState(isManager = true))

        has("menu_sync_loading", text("menu_sync_loading"))
        assertEquals(0, compose.onAllNodesWithTag("menu_sync_now").fetchSemanticsNodes().size)
    }

    @Test
    fun aLoadErrorOffersARetry() {
        show(MenuSyncUiState(isManager = true, loadError = "Accès refusé"))

        has("menu_sync_load_error", text("menu_sync_load_failed") + " Accès refusé")
        assertEquals(0, compose.onAllNodesWithTag("menu_sync_loading").fetchSemanticsNodes().size)
        compose.onNodeWithTag("menu_sync_retry").performClick()
        assertEquals(listOf("retry"), calls)
    }

    @Test
    fun upToDateWithTheLastSyncInBrusselsTime() {
        show(loaded())

        compose.onNodeWithTag("menu_sync_state").assertTextEquals(text("menu_sync_state_ok"))
        // 09:05 UTC is 10:05 in Brussels in December.
        has("menu_sync_last", "12/12 10:05")
        compose.onNodeWithTag("menu_sync_now").performScrollTo().assertIsEnabled().performClick()
        assertEquals(listOf("sync"), calls)
    }

    @Test
    fun theSevenStates() {
        val cases =
            listOf(
                syncStatus(pending = 3L) to text("menu_sync_state_pending", mapOf("count" to 3L)),
                syncStatus(error = "hubrise_unreachable") to text("menu_sync_state_offline"),
                syncStatus(error = "catalog_sync_held") to text("menu_sync_state_held"),
                syncStatus(error = "catalog_sync_failed") to text("menu_sync_state_error"),
                syncStatus(error = "hubrise_not_connected") to text("menu_sync_state_auth"),
                syncStatus(baseline = "none") to text("menu_sync_state_first"),
                syncStatus() to text("menu_sync_state_ok"),
            )
        var shown by mutableStateOf(loaded())
        compose.setContent {
            PiliTheme { ProvideUiText(AppLanguage.FR, catalog) { MenuSyncSection(shown, callbacks) } }
        }
        cases.forEach { (status, expected) ->
            shown = loaded(status)
            compose.waitForIdle()
            compose.onNodeWithTag("menu_sync_state").assertTextEquals(expected)
        }
    }

    @Test
    fun theErrorTextsOfTheThreeCodesSayNothingOfOnlineOrders() {
        listOf("catalog_sync_refused", "catalog_sync_held", "catalog_sync_failed").forEach { code ->
            val t = text("err_$code", mapOf("detail" to "x"))
            assertFalse(code, t.contains("commande"))
        }
        show(loaded(syncStatus(error = "catalog_sync_failed"), errorText = text("err_catalog_sync_failed", mapOf("detail" to "HTTP 500"))))
        compose.onNodeWithTag("menu_sync_error").assertTextContains("HTTP 500", substring = true)
    }

    @Test
    fun aSecondPillShowsWhatWaitsWhenTheStateIsAnother() {
        show(loaded(syncStatus(error = "hubrise_unreachable", pending = 2L)))

        compose.onNodeWithTag("menu_sync_pending").assertTextEquals(text("menu_sync_state_pending", mapOf("count" to 2L)))
    }

    @Test
    fun theButtonIsOffWhileThePassRuns() {
        show(loaded(syncing = true))

        compose.onNodeWithTag("menu_sync_now").performScrollTo().assertIsNotEnabled().assertTextContains(text("menu_sync_running"))
    }

    @Test
    fun theBannersOfHeldRejectedAndWaitingChanges() {
        show(loaded(syncStatus(held = 2L, rejected = 1L, waitingLink = 4L)))

        compose.onNodeWithTag("menu_sync_held").assertTextEquals(text("menu_sync_held", mapOf("count" to 2L)))
        compose.onNodeWithTag("menu_sync_rejected").assertTextEquals(text("menu_sync_rejected", mapOf("count" to 1L)))
        compose.onNodeWithTag("menu_sync_waiting_link").assertTextEquals(text("menu_sync_waiting_link", mapOf("count" to 4L)))
    }

    @Test
    fun theRefusedRowsInPlainWords() {
        val rows =
            listOf(
                refused(),
                refused(name = null, field = "price_cents", value = "1250", origin = "pos", outcome = "superseded", reason = null),
            )
        show(loaded(syncStatus(refused = rows)))

        listOf("Maki saumon", "Tableau de bord", "TVA sur place → E", "Refusée · vat_code: E", "12/12 10:05").forEach {
            has("menu_sync_refused_0", it)
        }
        listOf("Produit · pos-i13", "Caisse", "prix → 12,50", "Une modification plus récente a gagné").forEach {
            has("menu_sync_refused_1", it)
        }
    }

    @Test
    fun thePublishRowAndTheWaitingList() {
        val waiting = listOf(uniffi.pos_ffi.WaitingEntry("item", "pos-i7", null, "Associer au produit du tableau de bord"))
        show(loaded(syncStatus(publish = publishState("published", publishedAt = "2026-12-12T09:05:00Z"), waitingKeys = waiting)))

        compose.onNodeWithTag("menu_sync_publish_state").performScrollTo().assertTextContains("12/12 10:05", substring = true)
        compose.onNodeWithTag("menu_sync_publish_by").assertTextContains("Alice Dupont", substring = true)
        has("menu_sync_waiting_keys", "Produit · pos-i7")
        has("menu_sync_waiting_keys", "Associer au produit du tableau de bord")
    }

    @Test
    fun noPublishRowBeforeTheFirstSync() {
        show(loaded(syncStatus(baseline = "none")))

        assertEquals(0, compose.onAllNodesWithTag("menu_sync_publish").fetchSemanticsNodes().size)
    }
}
