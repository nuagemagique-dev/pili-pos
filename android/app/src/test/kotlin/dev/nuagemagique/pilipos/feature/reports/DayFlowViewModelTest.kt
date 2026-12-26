package dev.nuagemagique.pilipos.feature.reports

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.ui.components.NumPadKey
import io.mockk.coEvery
import io.mockk.coVerify
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import uniffi.pos_ffi.CashPosition
import uniffi.pos_ffi.MoneyDirection
import uniffi.pos_ffi.OpenShift
import uniffi.pos_ffi.PosException
import uniffi.pos_ffi.SocialResult
import uniffi.pos_ffi.User
import uniffi.pos_ffi.UserRole

/** "Ouvrir la journée" and "Fermer la journée": the steps, the count, the clock-outs, and what they never do. */
@OptIn(ExperimentalCoroutinesApi::class)
@Suppress("TooManyFunctions")
@RunWith(RobolectricTestRunner::class)
class DayFlowViewModelTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()
    private val bob = User(insz = BOB, name = "Bob", role = UserRole.WAITER, active = true, hasPin = true)
    private val refusal = PosException.Coded("fdm_unreachable", emptyMap())

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private class Rig(
        val reports: ReportsRig,
        val model: DayFlowViewModel,
    ) {
        val engine get() = reports.engine
        val state get() = model.state.value
        val flow get() = state.flow

        fun type(digits: String) = digits.forEach { model.press(NumPadKey.Digit(it)) }
    }

    private suspend fun TestScope.start(
        position: CashPosition = drawerPosition(),
        user: User = operatorUser,
    ): Rig {
        val f = reportsFixture(tmp.root)
        coEvery { f.engine.login(any(), any()) } returns user
        coEvery { f.engine.getCashPosition() } returns position
        coEvery { f.engine.listUsers() } returns listOf(operatorUser, bob)
        coEvery { f.engine.listOpenShifts() } returns
            listOf(OpenShift(OPERATOR_INSZ, "2026-10-17T08:00:00Z"), OpenShift(BOB, "2026-10-17T09:30:00Z"))
        coEvery { f.engine.moneyInOut(any(), any(), any(), any(), any()) } returns financial()
        coEvery { f.engine.clockOutEmployee(any()) } returns SocialResult(success = true, error = null)
        val reports = startReports(f, context)
        val model = DayFlowViewModel(reports.entry)
        runCurrent()
        return Rig(reports, model)
    }

    private fun TestScope.closing(
        r: Rig,
        step: DayStep = DayStep.ORDERS,
    ) {
        r.model.close(null)
        runCurrent()
        repeat(step.ordinal) {
            r.model.next(done = false)
            runCurrent()
        }
        assertEquals(step, r.flow?.step)
    }

    // ── Who and when ──────────────────────────────────────────────

    @Test
    fun aWaiterHasNoFlow() =
        runTest {
            val r = start(user = bob)

            r.model.refreshOffer()
            r.model.open()
            r.model.close(null)
            runCurrent()

            assertEquals(DayFlowState(), r.state)
            coVerify(exactly = 0) { r.engine.getOpenDay() }
        }

    @Test
    fun theOpeningIsOfferedOnlyBeforeTheFirstSaleAndTheFirstCount() =
        runTest {
            val r = start()

            for ((day, offered) in listOf(
                openDay(tickets = 0L, counted = false) to true,
                openDay(tickets = 0L, counted = true) to false,
                openDay(tickets = 1L, counted = false) to false,
            )) {
                coEvery { r.engine.getOpenDay() } returns day
                r.model.refreshOffer()
                runCurrent()
                assertEquals(offered, r.state.offerOpening)
            }
        }

    @Test
    fun aTillThatDoesNotAnswerOffersNothing() =
        runTest {
            val r = start()
            coEvery { r.engine.getOpenDay() } throws refusal

            r.model.refreshOffer()
            runCurrent()

            assertFalse(r.state.offerOpening)
        }

    // ── Opening ───────────────────────────────────────────────────

    @Test
    fun theOpeningIsOneSignedCountOfTheDrawer() =
        runTest {
            val r = start()
            r.model.open()
            runCurrent()
            assertEquals(DayStep.DRAWER, r.flow?.step)

            r.type("15000")
            r.model.saveCount()
            runCurrent()

            coVerify(exactly = 1) {
                r.engine.moneyInOut(OPERATOR_INSZ, 15_000L, MoneyDirection.DECLARATION, "declaration_tiroir", false)
            }
            assertNull(r.flow)
            assertEquals(r.reports.text("cash_declared"), r.reports.toastTexts().last())
        }

    // ── Closing ───────────────────────────────────────────────────

    @Test
    fun theClosingWalksThroughItsStepsAndTicksOnlyWhatWasDone() =
        runTest {
            val r = start()
            closing(r)

            r.model.next(done = true)
            r.model.next(done = false)
            r.model.next(done = true)
            runCurrent()

            assertEquals(DayStep.Z, r.flow?.step)
            assertEquals(setOf(DayStep.ORDERS, DayStep.STAFF), r.flow?.done)
            r.model.next(done = true)
            assertEquals(DayStep.Z, r.flow?.step)
            r.model.back()
            assertEquals(DayStep.STAFF, r.flow?.step)
            coVerify(exactly = 0) { r.engine.moneyInOut(any(), any(), any(), any(), any()) }
            coVerify(exactly = 0) { r.engine.clockOutEmployee(any()) }
            coVerify(exactly = 0) { r.engine.generateZReport(any()) }
        }

    @Test
    fun theGapShowsBeforeTheCountIsSignedAndStaysAfter() =
        runTest {
            val r = start(drawerPosition(expected = 20_000L))
            closing(r, DayStep.DRAWER)

            r.type("19650")
            assertEquals(-350L, r.flow?.drawer?.gapCents)
            coVerify(exactly = 0) { r.engine.moneyInOut(any(), any(), any(), any(), any()) }

            r.model.saveCount()
            runCurrent()

            assertEquals(DayStep.STAFF, r.flow?.step)
            assertEquals(19_650L, r.flow?.drawer?.signedCents)
            assertEquals(-350L, r.flow?.drawer?.signedGapCents)
            assertTrue(DayStep.DRAWER in r.flow!!.done)

            // Back on the step the count is done: it cannot be signed twice by mistake.
            r.model.back()
            r.type("1")
            r.model.saveCount()
            runCurrent()
            coVerify(exactly = 1) { r.engine.moneyInOut(any(), any(), any(), any(), any()) }
        }

    @Test
    fun withoutAFirstCountThereIsNoGap() =
        runTest {
            val r = start(NEVER_COUNTED)
            closing(r, DayStep.DRAWER)

            r.type("100")

            assertNull(r.flow?.drawer?.gapCents)
        }

    @Test
    fun nothingTypedIsNotACountOfZeroUntilTheDrawerIsSaidEmpty() =
        runTest {
            val r = start()
            closing(r, DayStep.DRAWER)

            r.model.saveCount()
            runCurrent()
            coVerify(exactly = 0) { r.engine.moneyInOut(any(), any(), any(), any(), any()) }

            r.model.emptyDrawer()
            r.model.saveCount()
            runCurrent()
            coVerify(exactly = 1) { r.engine.moneyInOut(OPERATOR_INSZ, 0L, any(), any(), false) }
        }

    @Test
    fun aRefusedCountKeepsTheAmountAndTheStep() =
        runTest {
            val r = start()
            closing(r, DayStep.DRAWER)
            coEvery { r.engine.moneyInOut(any(), any(), any(), any(), any()) } returns financial(success = false, error = "fdm_unreachable")

            r.type("500")
            r.model.saveCount()
            runCurrent()

            assertEquals(DayStep.DRAWER, r.flow?.step)
            assertEquals(500L, r.flow?.drawer?.enteredCents)
            assertFalse(r.flow!!.busy)
            assertEquals(r.reports.errorText("fdm_unreachable"), r.reports.toastTexts().last())
        }

    @Test
    fun whileACountIsSignedNothingElseMoves() =
        runTest {
            val r = start()
            closing(r, DayStep.DRAWER)
            val gate = CompletableDeferred<Unit>()
            coEvery { r.engine.moneyInOut(any(), any(), any(), any(), any()) } coAnswers {
                gate.await()
                financial()
            }
            r.type("500")
            r.model.saveCount()
            r.model.saveCount()
            runCurrent()

            r.model.quit()
            r.model.back()
            r.model.next(done = false)
            assertEquals(DayStep.DRAWER, r.flow?.step)

            gate.complete(Unit)
            runCurrent()
            assertEquals(DayStep.STAFF, r.flow?.step)
            coVerify(exactly = 1) { r.engine.moneyInOut(any(), any(), any(), any(), any()) }
        }

    // ── Staff ─────────────────────────────────────────────────────

    @Test
    fun aManagerClocksOutWhoIsStillOnShiftButNotThemself() =
        runTest {
            val r = start()
            closing(r, DayStep.STAFF)
            val (self, other) = r.flow!!.onShift!!
            assertTrue(self.self)
            assertEquals("Bob", other.name)

            r.model.clockOut(self)
            coEvery { r.engine.listOpenShifts() } returns listOf(OpenShift(OPERATOR_INSZ, "2026-10-17T08:00:00Z"))
            r.model.clockOut(other)
            runCurrent()

            coVerify(exactly = 1) { r.engine.clockOutEmployee(any()) }
            coVerify(exactly = 1) { r.engine.clockOutEmployee(BOB) }
            assertEquals(listOf(OPERATOR_INSZ), r.flow?.onShift?.map { it.insz })
            assertEquals("Départ enregistré · Bob", r.reports.toastTexts().last())
        }

    @Test
    fun aRefusedClockOutIsToldAndThePersonStays() =
        runTest {
            val r = start()
            closing(r, DayStep.STAFF)
            coEvery { r.engine.clockOutEmployee(any()) } returns SocialResult(success = false, error = "presence_training")

            r.model.clockOut(r.flow!!.onShift!!.last())
            runCurrent()

            assertEquals(2, r.flow?.onShift?.size)
            assertEquals(r.reports.errorText("presence_training"), r.reports.toastTexts().last())
            assertFalse(r.flow!!.busy)
        }

    // ── Z ─────────────────────────────────────────────────────────

    @Test
    fun theFiguresAreReadAtTheLastStepAndAgainWhenTheZIsArmed() =
        runTest {
            val r = start()
            closing(r, DayStep.Z)
            assertEquals(openDay(), r.flow?.figures)
            val callbacks = dayFlowCallbacks(r.model, r.reports.model) {}
            val later = openDay(tickets = 43L)
            coEvery { r.engine.getOpenDay() } returns later
            coEvery { r.engine.generateZReport(any()) } returns reportResult(reportNo = 8L, type = "Z")

            callbacks.onZ()
            runCurrent()
            assertEquals(later, r.flow?.figures)
            coVerify(exactly = 0) { r.engine.generateZReport(any()) }

            // The second tap signs; the figures on screen stay those of the day that was closed.
            coEvery { r.engine.getOpenDay() } returns openDay(tickets = 0L)
            callbacks.onZ()
            runCurrent()
            coVerify(exactly = 1) { r.engine.generateZReport(OPERATOR_INSZ) }
            assertEquals(later, r.flow?.figures)
            assertTrue(r.flow!!.zOutcome(r.reports.state.day)!!.generated)
        }

    @Test
    fun onlyAZAnsweredDuringTheFlowClosesIt() {
        val old = ReportOutcome(ReportKind.Z, reportResult(reportNo = 1L, type = "Z"))
        val flow = DayFlow(DayFlowKind.CLOSE, DayStep.Z, reportBefore = old)

        assertNull(flow.zOutcome(DayState(lastReport = old)))
        assertNull(flow.zOutcome(DayState(lastReport = ReportOutcome(ReportKind.X, reportResult()))))
        val z = ReportOutcome(ReportKind.Z, reportResult(reportNo = 2L, type = "Z"))
        assertEquals(z, flow.zOutcome(DayState(lastReport = z)))
    }

    @Test
    fun quittingSignsNothing() =
        runTest {
            val r = start()
            closing(r, DayStep.DRAWER)
            r.type("500")

            r.model.quit()
            runCurrent()

            assertNull(r.flow)
            coVerify(exactly = 0) { r.engine.moneyInOut(any(), any(), any(), any(), any()) }
        }

    private companion object {
        const val BOB = "90010100123"
        val NEVER_COUNTED = CashPosition(null, null, 0L, 0L, 0L, null)
    }
}
