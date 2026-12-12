package dev.nuagemagique.pilipos.feature.settings

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import dev.nuagemagique.pilipos.ui.components.fillWithKeypad
import dev.nuagemagique.pilipos.ui.text.ProvideUiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.pos_ffi.CatalogIssue
import uniffi.pos_ffi.Channel

@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
class HubriseSectionTest {
    @get:Rule
    val compose = createComposeRule()

    private val catalog = I18nTestSupport.catalog()
    private val calls = mutableListOf<String>()

    private val callbacks =
        HubriseCallbacks(
            onPull = { calls += "pull" },
            onExport = { calls += "export" },
            onChannelKind = { c, kind -> calls += "kind:${c.channel}:$kind" },
            onChannelCharge = { c, policy -> calls += "charge:${c.channel}:$policy" },
            onNewChannel = { calls += "new:$it" },
            onAddChannel = { calls += "addChannel" },
        )

    private fun text(
        key: String,
        vars: Map<String, Any> = emptyMap(),
    ): String = catalog.text(key, AppLanguage.FR, vars)

    private fun show(
        state: HubriseUiState,
        pending: Int = 0,
    ) {
        compose.setContent {
            PiliTheme { ProvideUiText(AppLanguage.FR, catalog) { HubriseSection(state, pending, callbacks) } }
        }
        compose.waitForIdle()
    }

    // ── Not set up ────────────────────────────────────────────────

    @Test
    fun withoutAPiliApiSectionItShowsTheInstallerNoteOnly() {
        show(connectedState(status = onlineStatus(configured = false)))

        compose.onNodeWithTag("hubrise_status").assertTextEquals(text("online_orders_not_set_up"))
        compose.onNodeWithTag("hubrise_help").assertIsDisplayed()
        compose.onNodeWithTag("hubrise_pending").assertDoesNotExist()
        compose.onNodeWithTag("hubrise_pull").assertDoesNotExist()
        compose.onNodeWithTag("catalog_export").assertDoesNotExist()
        compose.onNodeWithTag("hubrise_channels").assertDoesNotExist()
    }

    @Test
    fun beforeTheFirstAnswerNothingButTheTitleIsDrawn() {
        show(HubriseUiState(active = true, isManager = true))

        compose.onNodeWithTag("hubrise_status").assertTextEquals(text("online_orders_not_set_up"))
        compose.onNodeWithTag("hubrise_help").assertDoesNotExist()
        compose.onNodeWithTag("hubrise_pull").assertDoesNotExist()
    }

    // ── Set up ────────────────────────────────────────────────────

    @Test
    fun aHealthyLinkIsGreenWithThePendingCountAndThePullButton() {
        show(connectedState(), pending = 3)

        compose.onNodeWithTag("hubrise_status").assertTextEquals(text("online_orders_link_ok"))
        compose.onNodeWithTag("hubrise_pending").assertTextEquals(text("settings_hubrise_pending", mapOf("count" to 3)))
        compose.onNodeWithTag("hubrise_last_pull").assertIsDisplayed()
        compose.onNodeWithTag("hubrise_help").assertDoesNotExist()
        compose.onNodeWithTag("hubrise_auth_error").assertDoesNotExist()
        compose.onNodeWithTag("hubrise_pull").assertTextContains(text("online_orders_pull")).performClick()

        assertEquals(listOf("pull"), calls)
    }

    @Test
    fun neverPulledSaysJamais() {
        show(connectedState(status = onlineStatus(lastOkAt = null, catalogExportedAt = "2026-12-12T09:00:00Z")))

        compose.onNodeWithTag("hubrise_last_pull").assertIsDisplayed()
        compose.onNodeWithText(text("online_orders_never")).assertIsDisplayed()
    }

    @Test
    fun thePullButtonIsOffWhileItRuns() {
        show(connectedState().copy(pulling = true))

        compose.onNodeWithTag("hubrise_pull").assertIsNotEnabled()
    }

    @Test
    fun aRefusedKeyIsRedWithItsBanner() {
        show(connectedState(status = onlineStatus(authError = true)))

        compose.onNodeWithTag("hubrise_status").assertTextEquals(text("online_orders_link_problem"))
        compose.onNodeWithTag("hubrise_auth_error").assertTextContains(text("online_orders_auth"))
        compose.onNodeWithTag("hubrise_pull_error").assertDoesNotExist()
    }

    @Test
    fun aFailedPullShowsItsReasonAndEachBacklogItsBanner() {
        show(
            connectedState(
                status = onlineStatus(lastError = "timeout", pending = 2L, outboxError = "502", parked = 1L, failedOrders = 4L),
            ),
        )

        compose.onNodeWithTag("hubrise_pull_error").assertTextContains("timeout", substring = true)
        compose.onNodeWithTag("hubrise_outbox").assertTextContains(text("hubrise_health_outbox", mapOf("count" to 2L)))
        compose.onNodeWithTag("hubrise_parked").assertTextContains(text("hubrise_health_parked", mapOf("count" to 1L)))
        compose.onNodeWithTag("hubrise_failed").assertTextContains(text("online_orders_failed", mapOf("count" to 4L)))
    }

    @Test
    fun pendingUpdatesWithoutAnErrorShowNoBanner() {
        show(connectedState(status = onlineStatus(pending = 2L)))

        compose.onNodeWithTag("hubrise_outbox").assertDoesNotExist()
        compose.onNodeWithTag("hubrise_status").assertTextEquals(text("online_orders_link_ok"))
    }

    // ── Catalog export (manager) ──────────────────────────────────

    @Test
    fun aManagerExportsTheCatalogByHand() {
        show(connectedState())

        compose.onNodeWithTag("catalog_exported_at").assertIsDisplayed()
        compose.onNodeWithText(text("online_orders_never")).assertIsDisplayed()
        compose.onNodeWithTag("catalog_export_error").assertDoesNotExist()
        compose.onNodeWithTag("catalog_export_issues").assertDoesNotExist()
        compose.onNodeWithTag("catalog_export").assertTextContains(text("catalog_export_action")).performClick()

        assertEquals(listOf("export"), calls)
    }

    @Test
    fun theExportButtonIsOffWhileItRuns() {
        show(connectedState().copy(exporting = true))

        compose.onNodeWithTag("catalog_export").assertIsNotEnabled()
    }

    @Test
    fun aFailedExportShowsItsReason() {
        show(connectedState(status = onlineStatus(catalogExportedAt = "2026-12-12T09:00:00Z", catalogExportError = "403")))

        compose.onNodeWithTag("catalog_export_error").assertTextContains("403", substring = true)
    }

    @Test
    fun theIssuesOfTheLastExportAreListed() {
        val issues = listOf(CatalogIssue("pos-i12", "price missing"), CatalogIssue(null, "too many options"))
        show(connectedState().copy(lastExport = exportOutcome(issues)))

        compose.onNodeWithTag("catalog_export_issues").assertIsDisplayed()
        compose.onNodeWithText(text("catalog_export_issues", mapOf("count" to 2L))).assertIsDisplayed()
        compose.onNodeWithText("price missing · pos-i12").assertIsDisplayed()
        compose.onNodeWithText("too many options").assertIsDisplayed()
    }

    @Test
    fun aNonManagerHasThePullButNeitherTheExportNorTheChannels() {
        show(connectedState(manager = false))

        compose.onNodeWithTag("hubrise_pull").assertIsDisplayed()
        compose.onNodeWithTag("catalog_export").assertDoesNotExist()
        compose.onNodeWithTag("hubrise_channels").assertDoesNotExist()
    }

    @Test
    fun theErrorLineShowsTheRefusal() {
        show(connectedState().copy(error = "Refusé"))

        compose.onNodeWithTag("hubrise_error").assertTextEquals("Refusé")
    }

    // ── Channels (manager) ────────────────────────────────────────

    @Test
    fun eachChannelMarksItsKindAndItsChargePolicy() {
        show(connectedState())

        compose.onNodeWithTag("channel_Deliveroo_kind_platform").assertIsSelected()
        compose.onNodeWithTag("channel_Deliveroo_charge_exclude").assertIsSelected()
        compose.onNodeWithTag("channel_Webshop_kind_webshop").assertIsSelected()
        compose.onNodeWithTag("channel_Webshop_charge_include").assertIsSelected()
    }

    @Test
    fun aKindOrChargeTapSavesTheChannelWithTheNewSetting() {
        show(connectedState())

        compose.onNodeWithTag("channel_Deliveroo_kind_webshop").performClick()
        compose.onNodeWithTag("channel_Webshop_charge_exclude").performClick()

        assertEquals(listOf("kind:Deliveroo:webshop", "charge:Webshop:exclude"), calls)
    }

    @Test
    fun theNewChannelFieldForwardsWhatIsTypedOnTheKeypad() {
        show(connectedState().copy(newChannel = ""))

        compose.fillWithKeypad("hubrise_new_channel", "Uber")

        assertEquals(listOf("new:Uber"), calls)
    }

    @Test
    fun theAddChannelButtonCallsBackForANonBlankName() {
        show(connectedState().copy(newChannel = "Uber"))

        compose.onNodeWithTag("hubrise_add_channel").assertIsEnabled().performClick()

        assertEquals(listOf("addChannel"), calls)
    }

    @Test
    fun theAddChannelButtonIsOffForABlankName() {
        show(connectedState().copy(newChannel = "  "))

        compose.onNodeWithTag("hubrise_add_channel").assertIsNotEnabled()
    }

    @Test
    fun channelKindsMapToThePaymentTypeTheViewModelSaves() {
        val platform = Channel("X", ChannelKind.PLATFORM, ChannelPayment.APP, ChargePolicy.EXCLUDE)

        assertEquals(ChannelPayment.ONLINE, platform.withKind(ChannelKind.WEBSHOP).paymentType)
    }
}
