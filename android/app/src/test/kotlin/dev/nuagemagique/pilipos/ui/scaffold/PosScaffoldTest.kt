package dev.nuagemagique.pilipos.ui.scaffold

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import dev.nuagemagique.pilipos.feature.tables.table
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import dev.nuagemagique.pilipos.ui.fdm.FdmUiState
import dev.nuagemagique.pilipos.ui.state.IdleWarning
import dev.nuagemagique.pilipos.ui.text.ProvideUiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.pos_ffi.FdmSeverity
import java.time.Instant

@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
class PosScaffoldTest {
    @get:Rule
    val compose = createComposeRule()

    private val catalog = I18nTestSupport.catalog()
    private val blocking = FdmUiState(connected = false, severity = FdmSeverity.BLOCKING, code = "FDM_NOT_OPERATIONAL")
    private val calls = mutableListOf<String>()

    private val actions =
        HeaderActions(
            onTables = { calls += "tables" },
            onNewTakeaway = { calls += "takeaway" },
            onOnlineOrders = { calls += "online" },
            onOnlineAlert = { calls += "alert" },
            onReports = { calls += "reports" },
            onSettings = { calls += "settings" },
            onLock = { calls += "lock" },
            onOpenPin = { calls += "pin" },
            onPickTable = { calls += "pick:$it" },
            onCustomerName = { calls += "name:$it" },
            onCustomerPhone = { calls += "phone:$it" },
            onCloseCustomer = { calls += "close-customer" },
        )

    private fun show(
        area: HeaderArea,
        fdm: FdmUiState = blocking,
        header: HeaderUiState = HeaderUiState(area = area, userName = "Alice", roleKey = "role_admin", isManager = true),
        training: Boolean = false,
        overlay: @Composable BoxScope.() -> Unit = {},
    ) {
        compose.setContent {
            PiliTheme(training = training) {
                ProvideUiText(AppLanguage.FR, catalog) {
                    PosScaffoldContent(
                        header = header,
                        actions = actions,
                        fdm = fdm,
                        onCheckFdm = { calls += "check-fdm" },
                        training = training,
                        clock = "14:05",
                        overlay = overlay,
                    ) {
                        Box(Modifier.fillMaxSize().testTag("screen_content")) { Text("contenu") }
                    }
                }
            }
        }
        compose.waitForIdle()
    }

    // ── The idle lock countdown under the header (UX audit L4) ────

    @Test
    fun theIdleLockBannerSitsUnderTheHeaderAndTheHeaderStaysUsable() {
        compose.mainClock.autoAdvance = false
        show(
            HeaderArea.TABLES,
            fdm = FdmUiState(),
            header =
                HeaderUiState(
                    area = HeaderArea.TABLES,
                    userName = "Alice",
                    roleKey = "role_admin",
                    isManager = true,
                    idleWarning = IdleWarning(30_000L, 1L),
                ),
        )

        compose.onNodeWithTag("idle_lock_banner").assertIsDisplayed()
        compose.onNodeWithTag("idle_lock_text").assertTextEquals("Verrouillage dans 30 s · touchez l'écran pour rester connecté")
        val header = compose.onNodeWithTag("app_header").getUnclippedBoundsInRoot()
        val banner = compose.onNodeWithTag("idle_lock_banner").getUnclippedBoundsInRoot()
        assertTrue("the banner starts under the header", banner.top >= header.bottom)
        compose.onNodeWithTag("header_nav_reports").performClick()
        assertEquals(listOf("reports"), calls)
    }

    @Test
    fun noBannerWithoutAWarning() {
        show(HeaderArea.TABLES, fdm = FdmUiState())

        compose.onNodeWithTag("idle_lock_banner").assertDoesNotExist()
    }

    // ── Late online orders under the header (UX audit O3) ─────────

    private fun late(
        area: HeaderArea,
        count: Int,
    ) = show(
        area,
        fdm = FdmUiState(),
        header =
            HeaderUiState(
                area = area,
                userName = "Alice",
                roleKey = "role_admin",
                isManager = true,
                hubriseVisible = true,
                lateOrders = count,
            ),
    )

    @Test
    fun theLateBannerSitsUnderTheHeaderWithItsCountAndOpensTheAlert() {
        late(HeaderArea.TABLES, 3)

        compose.onNodeWithTag("late_online_banner").assertIsDisplayed()
        compose.onNodeWithTag("late_online_text").assertTextEquals("3 commandes en ligne attendent une réponse depuis trop longtemps")
        val header = compose.onNodeWithTag("app_header").getUnclippedBoundsInRoot()
        val banner = compose.onNodeWithTag("late_online_banner").getUnclippedBoundsInRoot()
        assertTrue("the banner starts under the header", banner.top >= header.bottom)
        val view = compose.onNodeWithTag("late_online_view").getUnclippedBoundsInRoot()
        assertTrue("the button is at least 48 dp high", (view.bottom - view.top).value >= 48f)
        compose.onNodeWithTag("late_online_view").performClick()
        assertEquals(listOf("alert"), calls)
    }

    @Test
    fun theLateBannerUsesTheSingularForOneOrder() {
        late(HeaderArea.ORDER, 1)

        compose.onNodeWithTag("late_online_text").assertTextEquals("1 commande en ligne attend une réponse depuis trop longtemps")
    }

    @Test
    fun aNewOrderShowsInTheStripWithTheTimeToAnswerBy() {
        val header = HeaderUiState(area = HeaderArea.CHECKOUT, userName = "Alice", hubriseVisible = true, waitingOrders = 1)
        show(HeaderArea.CHECKOUT, FdmUiState(), header.copy(answerBy = Instant.parse("2026-10-09T10:33:00Z")))

        compose.onNodeWithTag("late_online_text").assertTextEquals("Nouvelle commande en ligne à accepter avant 12:33")
        compose.onNodeWithTag("late_online_view").performClick()
        assertEquals(listOf("alert"), calls)
    }

    @Test
    fun theStripCountsSeveralNewOrders() {
        show(HeaderArea.ORDER, FdmUiState(), HeaderUiState(area = HeaderArea.ORDER, userName = "Alice", waitingOrders = 3))

        compose.onNodeWithTag("late_online_text").assertTextEquals("3 nouvelles commandes en ligne à accepter")
    }

    @Test
    fun theAlertComesUpEverywhereButDuringAPaymentAndOnTheBoard() {
        assertEquals(setOf(HeaderArea.CHECKOUT, HeaderArea.WEBSHOP), HeaderArea.entries.filterNot { it.showsOnlineAlert }.toSet())
    }

    @Test
    fun noLateBannerWithoutLateOrdersOrOnTheBoardItself() {
        late(HeaderArea.TABLES, 0)
        compose.onNodeWithTag("late_online_banner").assertDoesNotExist()
    }

    @Test
    fun theBoardKeepsItsOwnAlarmAndShowsNoLateBanner() {
        late(HeaderArea.WEBSHOP, 2)

        compose.onNodeWithTag("late_online_banner").assertDoesNotExist()
    }

    // ── The FDM veil (PD209) ──────────────────────────────────────

    private fun assertVeil(
        area: HeaderArea,
        shown: Boolean,
    ) {
        show(area)
        if (shown) {
            compose.onNodeWithTag("fdm_veil").assertIsDisplayed()
        } else {
            compose.onNodeWithTag("fdm_veil").assertDoesNotExist()
        }
        compose.onNodeWithTag("app_header").assertIsDisplayed()
        compose.onNodeWithTag("screen_content").assertExists()
    }

    @Test
    fun theVeilCoversTheTablesWhileTheFdmIsBlocking() {
        assertEquals(true, HeaderArea.TABLES.isSales)
        assertVeil(HeaderArea.TABLES, shown = true)
    }

    @Test
    fun theVeilCoversTheOrderScreenWhileTheFdmIsBlocking() {
        assertEquals(true, HeaderArea.ORDER.isSales)
        assertVeil(HeaderArea.ORDER, shown = true)
    }

    @Test
    fun theVeilCoversTheCheckoutWhileTheFdmIsBlocking() {
        assertEquals(true, HeaderArea.CHECKOUT.isSales)
        assertVeil(HeaderArea.CHECKOUT, shown = true)
    }

    @Test
    fun theVeilIsNotDrawnOnReports() {
        assertEquals(false, HeaderArea.REPORTS.isSales)
        assertVeil(HeaderArea.REPORTS, shown = false)
    }

    @Test
    fun theVeilIsNotDrawnOnSettings() {
        assertEquals(false, HeaderArea.SETTINGS.isSales)
        assertVeil(HeaderArea.SETTINGS, shown = false)
    }

    @Test
    fun theVeilIsNotDrawnOnTheOnlineOrdersBoard() {
        assertEquals(false, HeaderArea.WEBSHOP.isSales)
        assertVeil(HeaderArea.WEBSHOP, shown = false)
    }

    @Test
    fun noVeilOnAWarningReading() {
        show(HeaderArea.TABLES, fdm = FdmUiState(connected = true, severity = FdmSeverity.WARNING))

        compose.onNodeWithTag("fdm_veil").assertDoesNotExist()
        compose.onNodeWithTag("screen_content").assertIsDisplayed()
    }

    @Test
    fun noVeilOnAHealthyReading() {
        show(HeaderArea.ORDER, fdm = FdmUiState(connected = true, severity = FdmSeverity.INFO))

        compose.onNodeWithTag("fdm_veil").assertDoesNotExist()
        compose.onNodeWithTag("screen_content").assertIsDisplayed()
    }

    @Test
    fun theRetryButtonOfTheVeilCallsTheCheck() {
        show(HeaderArea.ORDER)

        compose.onNodeWithTag("fdm_veil_retry").performClick()

        assertEquals(listOf("check-fdm"), calls)
    }

    @Test
    fun theHeaderStaysUsableUnderTheVeilSoReportsAreReachable() {
        show(HeaderArea.TABLES)

        compose.onNodeWithTag("fdm_veil").assertIsDisplayed()
        compose.onNodeWithTag("header_nav_reports").performClick()
        compose.onNodeWithTag("header_lock").performClick()

        assertEquals(listOf("reports", "lock"), calls)
    }

    // ── Frame ─────────────────────────────────────────────────────

    @Test
    fun theHeaderTheContentAndTheOverlayAreDrawn() {
        show(
            HeaderArea.TABLES,
            fdm = FdmUiState(connected = true),
            overlay = { Box(Modifier.testTag("screen_overlay")) { Text("dialogue") } },
        )

        compose.onNodeWithTag("app_header").assertIsDisplayed()
        compose.onNodeWithTag("screen_content").assertIsDisplayed()
        compose.onNodeWithTag("screen_overlay").assertIsDisplayed()
        compose.onNodeWithTag("header_clock").assertIsDisplayed()
    }

    @Test
    fun noTrainingBannerInTheStandardMode() {
        show(HeaderArea.TABLES, fdm = FdmUiState(connected = true))
        compose.onNodeWithTag("training_banner").assertDoesNotExist()
    }

    @Test
    fun inTrainingModeTheBannerSitsBetweenTheHeaderAndTheContent() {
        show(HeaderArea.TABLES, fdm = FdmUiState(connected = true), training = true)
        compose.onNodeWithTag("training_banner").assertIsDisplayed()
        compose.onNodeWithTag("screen_content").assertIsDisplayed()
    }

    @Test
    fun theOwnPinDialogOpensFromTheHeaderStateAndSitsAboveTheContent() {
        show(
            HeaderArea.TABLES,
            fdm = FdmUiState(connected = true),
            header = HeaderUiState(area = HeaderArea.TABLES, userName = "Alice", roleKey = "role_admin", pinOpen = true),
        )

        compose.onNodeWithTag("pili_dialog").assertIsDisplayed()
        compose.onNodeWithTag("pin_pad").assertIsDisplayed()
    }

    @Test
    fun theTablePickerOfTheTableChipSitsAboveTheContentAndATapOnAFreeTableCallsBack() {
        val tables = listOf(table(9), table(4, orderId = 44L, lines = 1, totalCents = 900))
        show(
            HeaderArea.ORDER,
            fdm = FdmUiState(connected = true),
            header =
                HeaderUiState(
                    area = HeaderArea.ORDER,
                    userName = "Alice",
                    roleKey = "role_admin",
                    tableNumber = 12,
                    dineInOrder = true,
                    canMoveTable = true,
                    tablePicker = tables,
                ),
        )

        compose.onNodeWithTag("table_picker").assertIsDisplayed()
        compose.onNodeWithTag("pick_table_4").assertIsNotEnabled()
        compose.onNodeWithTag("pick_table_9").performClick()

        assertEquals(listOf("pick:9"), calls)
    }

    @Test
    fun theTablePickerTitleNamesTheTableWithItsZone() {
        show(
            HeaderArea.ORDER,
            fdm = FdmUiState(connected = true),
            header =
                HeaderUiState(
                    area = HeaderArea.ORDER,
                    userName = "Alice",
                    roleKey = "role_admin",
                    tableNumber = 12,
                    tableLabel = "B-12",
                    dineInOrder = true,
                    canMoveTable = true,
                    tablePicker = listOf(table(9, zone = "B")),
                ),
        )

        compose.onNodeWithText("Déplacer · Table B-12").assertIsDisplayed()
        compose.onNodeWithTag("pick_table_9").assertTextContains("B-9", substring = true)
    }

    // ── The customer dialogs of a numbered takeaway (UX audit T2) ──

    private fun takeawayHeader(step: CustomerStep?) =
        HeaderUiState(
            area = HeaderArea.ORDER,
            userName = "Alice",
            roleKey = "role_admin",
            isManager = true,
            takeawayOrder = true,
            takeawayLabel = "E-61",
            customerEditable = true,
            customerStep = step,
        )

    @Test
    fun theNameStepShowsTheNameDialogAndHandsTheNameBack() {
        show(HeaderArea.ORDER, fdm = FdmUiState(), header = takeawayHeader(CustomerStep.NAME))

        compose.onNodeWithTag("customer_name_dialog").assertIsDisplayed()
        compose.onNodeWithTag("customer_name_confirm").performClick()
        assertEquals(listOf("name:"), calls)
    }

    @Test
    fun thePhoneStepShowsThePhoneDialogAndSkipClosesIt() {
        show(HeaderArea.ORDER, fdm = FdmUiState(), header = takeawayHeader(CustomerStep.PHONE))

        compose.onNodeWithTag("customer_phone_dialog").assertIsDisplayed()
        compose.onNodeWithTag("customer_phone_skip").performClick()
        assertEquals(listOf("close-customer"), calls)
    }

    @Test
    fun noStepShowsNoCustomerDialog() {
        show(HeaderArea.ORDER, fdm = FdmUiState(), header = takeawayHeader(null))

        compose.onNodeWithTag("customer_name_dialog").assertDoesNotExist()
        compose.onNodeWithTag("customer_phone_dialog").assertDoesNotExist()
    }
}
