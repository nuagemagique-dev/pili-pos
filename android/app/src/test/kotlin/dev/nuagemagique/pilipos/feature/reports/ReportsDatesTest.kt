package dev.nuagemagique.pilipos.feature.reports

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.text.TextLayoutResult
import com.github.takahirom.roborazzi.captureRoboImage
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import dev.nuagemagique.pilipos.ui.fdm.FdmUiState
import dev.nuagemagique.pilipos.ui.scaffold.DeviceLights
import dev.nuagemagique.pilipos.ui.scaffold.FakeProbe
import dev.nuagemagique.pilipos.ui.scaffold.HeaderActions
import dev.nuagemagique.pilipos.ui.scaffold.HeaderArea
import dev.nuagemagique.pilipos.ui.scaffold.HeaderUiState
import dev.nuagemagique.pilipos.ui.scaffold.PosScaffoldContent
import dev.nuagemagique.pilipos.ui.scaffold.StatusLights
import dev.nuagemagique.pilipos.ui.text.ProvideUiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.pos_ffi.GiftVoucherMovement
import uniffi.pos_ffi.GiftVoucherView

/**
 * The dates, the times and the amounts of the lists of the reports screen stand on one line (seen on the till,
 * 2026-12-26: the Z history cut its dates over three), with goldens of the Z history in the three languages.
 */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
class ReportsDatesTest {
    @get:Rule
    val rule = createComposeRule()

    private val catalog = I18nTestSupport.catalog()
    private val header = HeaderUiState(area = HeaderArea.REPORTS, userName = "Alice Dupont", roleKey = "role_admin", isManager = true)

    private var language by mutableStateOf(AppLanguage.FR)
    private var state by mutableStateOf(ReportsState(signedIn = true))
    private var sales by mutableStateOf(SalesState())
    private var invoices by mutableStateOf(InvoicesState())

    private fun show() {
        rule.setContent {
            PiliTheme {
                ProvideUiText(language, catalog) {
                    PosScaffoldContent(
                        header = header,
                        actions = HeaderActions(),
                        fdm = FdmUiState(connected = true),
                        onCheckFdm = {},
                        training = false,
                        clock = "12:30",
                        lights = { StatusLights(FdmUiState(connected = true), DeviceLights(FakeProbe()), hubriseVisible = false) },
                        overlay = { ReportsOverlay(state, ReportsDelivery(), RefundUi(), ReportsCallbacks(), invoices) },
                    ) { ReportsContent(state, ReportsCallbacks(), invoices = invoices, sales = sales) }
                }
            }
        }
        rule.waitForIdle()
    }

    /** Every date, time and amount on screen in the three languages: none is cut or goes on over a second line. */
    private fun assertWhole(atLeast: Int) {
        for (l in AppLanguage.entries) {
            language = l
            rule.waitForIdle()
            var seen = 0
            rule.onAllNodes(hasText, useUnmergedTree = true).fetchSemanticsNodes().forEach { node ->
                val text = node.config[SemanticsProperties.Text].joinToString("") { it.text }
                val layouts = mutableListOf<TextLayoutResult>()
                node.config[SemanticsActions.GetTextLayoutResult].action?.invoke(layouts)
                val layout = layouts.single()
                WHOLE.findAll(text).forEach { value ->
                    seen++
                    val first = layout.getLineForOffset(value.range.first)
                    assertEquals("$l: ${value.value} in '$text' is on one line", first, layout.getLineForOffset(value.range.last))
                    assertTrue("$l: '$text' is cut", layout.getLineRight(first) - layout.getLineLeft(first) <= layout.size.width + 1f)
                }
            }
            assertTrue("$l: only $seen dates, times and amounts", seen >= atLeast)
        }
    }

    private val hasText =
        SemanticsMatcher("has a text layout") {
            SemanticsActions.GetTextLayoutResult in it.config && SemanticsProperties.Text in it.config
        }

    // ── Z history ─────────────────────────────────────────────────

    /** A till after three years, then one with its first reports. */
    private val history = listOf(1_096L, 1_095L, 1_094L, 104L, 5L, 4L).map { zSummary(it, userFiscalEventId = it + 1) } + zSummary(3L)

    private fun captureHistory(
        l: AppLanguage,
        name: String,
    ) {
        language = l
        state = state.copy(day = DayState(zListOpen = true, zHistory = history))
        show()
        rule.onRoot().captureRoboImage("src/test/screenshots/reports/$name.png")
    }

    @Test
    fun zHistoryFrench() = captureHistory(AppLanguage.FR, "reports_z_history_fr")

    @Test
    fun zHistoryEnglish() = captureHistory(AppLanguage.EN, "reports_z_history_en")

    @Test
    fun zHistoryChinese() = captureHistory(AppLanguage.ZH, "reports_z_history_zh")

    @Test
    fun theZHistoryKeepsEveryDateOnOneLine() {
        state = state.copy(day = DayState(zListOpen = true, zHistory = history))
        show()

        assertWhole(atLeast = history.size)
    }

    // ── The other lists ───────────────────────────────────────────

    @Test
    fun theTicketsAndTheInvoicesKeepThemOnOneLine() {
        val copyables = listOf(copyable(41_234L, totalCents = -LARGE), copyable(41_233L, label = "P", totalCents = LARGE))
        val refundables = listOf(refundable(41_234L))
        val rows = mergeRows(copyables, refundables)
        val tickets = TicketsState(loaded = true, copyable = copyables, refundable = refundables, rows = rows, canCorrect = true)
        state = state.copy(tab = ReportsTab.TICKETS, tickets = tickets)
        val issued = listOf(invoiceSummary(3L).copy(totalCents = LARGE), invoiceSummary(2L, "failed"))
        invoices = InvoicesState(invoices = issued, canCopy = true)
        show()

        assertWhole(atLeast = 8)
    }

    @Test
    fun theSalesToRefundKeepThemOnOneLine() {
        val refundables = listOf(refundable(41_234L).copy(totalCents = LARGE), refundable(3L))
        val tickets = TicketsState(loaded = true, refundable = refundables)
        state = state.copy(tab = ReportsTab.TICKETS, tickets = tickets, refundFlow = RefundFlow())
        show()

        assertWhole(atLeast = 4)
    }

    @Test
    fun theDaysOfTheSalesReportKeepThemOnOneLine() {
        val report = salesReport(from = "2026-10-16")
        val days = report.days.map { it.copy(totalCents = LARGE, zTotalCents = it.zTotalCents?.let { LARGE - 200L }) }
        state = state.copy(tab = ReportsTab.SALES)
        sales = SalesState(from = "2026-10-16", to = "2026-10-17", report = report.copy(days = days), businessDate = "2026-10-17")
        show()

        assertWhole(atLeast = 8)
    }

    @Test
    fun theGiftVouchersKeepThemOnOneLine() {
        val movements =
            listOf(
                GiftVoucherMovement("issue", LARGE, "2026-10-01", "N 41234"),
                GiftVoucherMovement("redeem", 2_000L, "2026-10-05", "N 41240"),
            )
        val voucher = GiftVoucherView(7L, "**** **** 9095", LARGE, LARGE, "2026-10-01", "2027-10-01", "active", false, movements)
        state =
            state.copy(
                tab = ReportsTab.VOUCHERS,
                vouchers = VouchersState(enabled = true, manager = true, found = voucher, list = listOf(voucher), open = 7L),
            )
        show()

        assertWhole(atLeast = 8)
    }

    private companion object {
        /** 12 345,67 €, a very good day. */
        const val LARGE = 1_234_567L

        /** A date, a time or an amount, in the ways the screen writes them. */
        val WHOLE = Regex("\\d{2}[/.]\\d{2}[/.]\\d{4}|\\b\\d{2}:\\d{2}\\b|-?\\d[\\d\\s\\u00a0\\u202f]*,\\d{2}[\\s\\u00a0\\u202f]€")
    }
}
