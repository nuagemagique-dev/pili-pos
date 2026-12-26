package dev.nuagemagique.pilipos.feature.reports

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import dev.nuagemagique.pilipos.feature.tables.table
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import dev.nuagemagique.pilipos.ui.components.AmountEntryState
import dev.nuagemagique.pilipos.ui.format.formatEuro
import dev.nuagemagique.pilipos.ui.text.ProvideUiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.pos_ffi.CashPosition

/** What the guided opening and closing draw at each step, and what their buttons call. */
@Suppress("TooManyFunctions")
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
class DayFlowContentTest {
    @get:Rule
    val compose = createComposeRule()

    private val catalog = I18nTestSupport.catalog()
    private val calls = mutableListOf<String>()
    private val callbacks =
        DayFlowCallbacks(
            onOpen = { calls += "open" },
            onClose = { calls += "close" },
            onQuit = { calls += "quit" },
            onBack = { calls += "back" },
            onNext = { calls += "next:$it" },
            onTables = { calls += "tables" },
            onEmptyDrawer = { calls += "empty" },
            onSaveCount = { calls += "save" },
            onClockOut = { calls += "out:${it.insz}" },
            onZ = { calls += "z" },
        )
    private val closing = DayFlow(DayFlowKind.CLOSE)

    private fun show(
        flow: DayFlow,
        day: DayState = DayState(),
    ) {
        compose.setContent {
            PiliTheme { ProvideUiText(AppLanguage.FR, catalog) { DayFlowContent(flow, day, callbacks) } }
        }
        compose.waitForIdle()
    }

    private fun tap(tag: String) = compose.onNodeWithTag(tag).performClick()

    private fun absent(vararg tags: String) = tags.forEach { compose.onNodeWithTag(it).assertDoesNotExist() }

    private fun showTab(flows: DayFlowState) {
        compose.setContent {
            PiliTheme {
                ProvideUiText(AppLanguage.FR, catalog) { DayTab(DayState(), DayCallbacks(), flows = flows, flowCallbacks = callbacks) }
            }
        }
        compose.waitForIdle()
    }

    @Test
    fun theDayTabOffersTheClosingAndTheOpeningWhenItIsDue() {
        showTab(DayFlowState(manager = true, offerOpening = true))

        tap("day_flow_start_open")
        tap("day_flow_start_close")
        assertEquals(listOf("open", "close"), calls)
        // The usual buttons stay.
        compose.onNodeWithTag("report_z").assertIsDisplayed()
    }

    @Test
    fun theDayTabOfAWaiterHasNoFlow() {
        showTab(DayFlowState())

        absent("day_flow_start_open", "day_flow_start_close")
    }

    @Test
    fun nothingOpenGoesOnWithOneTap() {
        show(closing)

        compose.onNodeWithTag("day_flow_step_orders").assertIsSelected()
        compose.onNodeWithTag("day_flow_clear").assertIsDisplayed()
        absent("day_flow_back", "day_flow_skip", "day_flow_tables")
        tap("day_flow_next")
        tap("day_flow_quit")
        assertEquals(listOf("next:true", "quit"), calls)
    }

    @Test
    fun theOpeningIsLeftWithoutSigningAnything() {
        show(DayFlow(DayFlowKind.OPEN))

        compose.onNodeWithTag("day_flow_quit").assertIsDisplayed().assertTextEquals("Quitter")
        tap("day_flow_quit")
        assertEquals(listOf("quit"), calls)
    }

    @Test
    fun openOrdersAreListedAndCanBeSkippedOrSettled() {
        show(closing, DayState(openTables = listOf(table(4, orderId = 40L, lines = 2, totalCents = 4_730))))

        compose.onNodeWithTag("report_z_open").assertIsDisplayed()
        absent("day_flow_next", "day_flow_clear")
        tap("day_flow_tables")
        tap("day_flow_skip")
        assertEquals(listOf("tables", "next:false"), calls)
    }

    @Test
    fun aCardPaymentWithoutASaleIsToldToo() {
        show(closing, DayState(unsettled = listOf(unsettled(1L, table = 4))))

        compose.onNodeWithTag("report_z_unsettled").assertIsDisplayed()
        absent("day_flow_tables", "day_flow_next")
        compose.onNodeWithTag("day_flow_skip").assertIsEnabled()
    }

    @Test
    fun theDrawerShowsWhatIsExpectedAndTheGapBeforeSaving() {
        val drawer = DrawerCount(drawerPosition(expected = 32_450L), AmountEntryState("32100"))
        show(closing.copy(step = DayStep.DRAWER, drawer = drawer))

        compose.onNodeWithTag("day_flow_expected").assertTextEquals("324,50 €")
        compose.onNodeWithTag("day_flow_counted").assertTextEquals("321,00 €")
        compose.onNodeWithTag("day_flow_gap").assertTextEquals("-3,50 €")
        tap("day_flow_save")
        tap("day_flow_skip")
        tap("day_flow_back")
        assertEquals(listOf("save", "next:false", "back"), calls)
    }

    @Test
    fun anUntypedDrawerCannotBeSavedAndAnEmptyOneIsSaidWithItsButton() {
        show(closing.copy(step = DayStep.DRAWER, drawer = DrawerCount(drawerPosition())))

        compose.onNodeWithTag("day_flow_save").assertIsNotEnabled()
        absent("day_flow_gap")
        tap("day_flow_empty_drawer")
        assertEquals(listOf("empty"), calls)
    }

    @Test
    fun aDrawerNeverCountedSaysSoInsteadOfAnAmount() {
        val never = CashPosition(null, null, 0L, 0L, 0L, null)
        show(DayFlow(DayFlowKind.OPEN, drawer = DrawerCount(never, AmountEntryState("15000"))))

        compose.onNodeWithTag("day_flow_never_counted").assertIsDisplayed()
        compose.onNodeWithTag("day_flow_title").assertTextEquals("Ouvrir la journée")
        // The opening is one step: no bar, nothing to skip but leaving.
        absent("day_flow_expected", "day_flow_gap", "day_flow_step_orders", "day_flow_skip", "day_flow_back")
        compose.onNodeWithTag("day_flow_save").assertIsEnabled()
    }

    @Test
    fun aSignedCountIsShownWithoutAPad() {
        val drawer = DrawerCount(drawerPosition(), AmountEntryState("32450"), signedCents = 32_450L, signedGapCents = 0L)
        show(closing.copy(step = DayStep.DRAWER, drawer = drawer, done = setOf(DayStep.DRAWER)))

        compose.onNodeWithTag("day_flow_signed").assertIsDisplayed()
        compose.onNodeWithTag("day_flow_gap").assertTextEquals("Aucun")
        absent("day_flow_save", "day_flow_empty_drawer", "numpad_key_1")
        compose.onNodeWithTag("day_flow_next").assertIsEnabled()
    }

    @Test
    fun whoIsOnShiftCanBeClockedOutButNotOneself() {
        val people =
            listOf(
                OnShift("1", "Alice", "2026-10-17T08:00:00Z", self = true),
                OnShift("2", "Bob", "2026-10-17T09:30:00Z", self = false),
            )
        show(closing.copy(step = DayStep.STAFF, onShift = people))

        absent("day_flow_out_1", "day_flow_next")
        tap("day_flow_out_2")
        tap("day_flow_skip")
        assertEquals(listOf("out:2", "next:false"), calls)
    }

    @Test
    fun withNobodyElseOnShiftTheClosingGoesOn() {
        show(closing.copy(step = DayStep.STAFF, onShift = listOf(OnShift("1", "Alice", "2026-10-17T08:00:00Z", self = true))))

        compose.onNodeWithTag("day_flow_staff_none").assertIsDisplayed()
        tap("day_flow_next")
        assertEquals(listOf("next:true"), calls)
    }

    @Test
    fun theLastStepSumsTheDayAndSignsWithTheUsualZButton() {
        show(closing.copy(step = DayStep.Z, figures = openDay()))

        compose.onNodeWithTag("day_flow_sales").assertTextEquals(formatEuro(184_350L))
        compose.onNodeWithTag("day_flow_cash").assertTextEquals("521,50 €")
        compose.onNodeWithTag("day_flow_card").assertTextEquals(formatEuro(132_200L))
        absent("day_flow_other", "day_flow_rounding")
        compose.onNodeWithTag("day_flow_drawer").assertTextEquals("Non compté")
        tap("report_z")
        assertEquals(listOf("z"), calls)
    }

    @Test
    fun theOtherWaysToPayAndTheRoundingShowOnlyWhenThereAreSome() {
        show(closing.copy(step = DayStep.Z, figures = openDay(otherCents = 1_200L, roundingCents = -2L)))

        compose.onNodeWithTag("day_flow_other").assertTextEquals("12,00 €")
        compose.onNodeWithTag("day_flow_rounding").assertTextEquals("-0,02 €")
    }

    @Test
    fun aClosedDayOnlyLeavesTheEnd() {
        val z = ReportOutcome(ReportKind.Z, reportResult(reportNo = 8L, type = "Z"))
        show(closing.copy(step = DayStep.Z), DayState(lastReport = z))

        compose.onNodeWithTag("report_result").assertIsDisplayed()
        absent("report_z", "day_flow_quit", "day_flow_back")
        tap("day_flow_finish")
        assertEquals(listOf("quit"), calls)
    }

    @Test
    fun aRefusedZSaysWhyAndCanBeTriedAgain() {
        val refused = ReportOutcome(ReportKind.Z, null, failure = "Aucun événement à clôturer")
        show(closing.copy(step = DayStep.Z), DayState(lastReport = refused))

        compose.onNodeWithTag("report_result_failure").assertIsDisplayed()
        compose.onNodeWithTag("report_z").assertIsEnabled()
        absent("day_flow_finish")
    }

    @Test
    fun whileTheZIsSignedNothingLeavesTheStep() {
        show(closing.copy(step = DayStep.Z), DayState(loadingKind = ReportKind.Z))

        compose.onNodeWithTag("day_flow_quit").assertIsNotEnabled()
        compose.onNodeWithTag("day_flow_back").assertIsNotEnabled()
    }
}
