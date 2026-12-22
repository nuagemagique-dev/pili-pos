package dev.nuagemagique.pilipos.feature.reports

import android.content.Context
import androidx.test.core.app.ApplicationProvider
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
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import uniffi.pos_ffi.FinancialResult
import uniffi.pos_ffi.PaymentMethod
import uniffi.pos_ffi.PosException
import uniffi.pos_ffi.StaffSwitch

/** The payment correction while one tap switches staff: signed without a PIN, unless the engine still wants it. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class ReportsStaffSwitchTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    /** The correction of a cash sale, the card picked as the right method. */
    private suspend fun TestScope.start(enabled: Boolean = true): ReportsRig {
        val f = reportsFixture(tmp.root)
        coEvery { f.engine.getStaffSwitch() } returns StaffSwitch(enabled, if (enabled) listOf(OPERATOR_INSZ) else emptyList())
        coEvery { f.engine.listSalePayments(5L) } returns salePayments(5L)
        val r = startReports(f, context)
        r.model.openCorrection(TicketRow(5L, 5L, 4, 1000L, "2026-10-09T12:00:00", TicketKind.SALE, copyable(5L), null))
        runCurrent()
        r.model.pickCorrectionMethod(PaymentMethod.CARD)
        return r
    }

    @Test
    fun theCorrectionIsSignedWithoutAPin() =
        runTest {
            val r = start()
            coEvery { r.engine.correctPayment(any(), any(), any(), any(), any()) } returns financial()

            r.model.confirmCorrection()
            runCurrent()

            coVerify(exactly = 1) { r.engine.correctPayment(5L, 0, PaymentMethod.CARD, OPERATOR_INSZ, null) }
            assertNull(r.state.correctionFlow)
            assertTrue(r.toastTexts().contains(r.text("reports_pc_done")))
        }

    @Test
    fun aDoubleTapSignsOnce() =
        runTest {
            val r = start()
            val answer = CompletableDeferred<FinancialResult>()
            coEvery { r.engine.correctPayment(any(), any(), any(), any(), any()) } coAnswers { answer.await() }

            r.model.confirmCorrection()
            r.model.confirmCorrection()
            runCurrent()
            answer.complete(financial())
            runCurrent()

            coVerify(exactly = 1) { r.engine.correctPayment(any(), any(), any(), any(), any()) }
        }

    @Test
    fun whenTheEngineStillWantsThePinThePadOpens() =
        runTest {
            val r = start()
            coEvery { r.engine.correctPayment(any(), any(), any(), any(), null) } returns financial(false, "pin_required")

            r.model.confirmCorrection()
            runCurrent()

            assertTrue(r.state.correctionFlow!!.askPin)
            assertEquals(emptyList<String>(), r.toastTexts())
        }

    @Test
    fun aPinRequiredThrownByTheEngineOpensThePadToo() =
        runTest {
            val r = start()
            coEvery { r.engine.correctPayment(any(), any(), any(), any(), null) } throws PosException.Coded("pin_required", emptyMap())

            r.model.confirmCorrection()
            runCurrent()

            assertTrue(r.state.correctionFlow!!.askPin)
        }

    @Test
    fun anyOtherRefusalIsAToastAndTheChoicesStay() =
        runTest {
            val r = start()
            coEvery { r.engine.correctPayment(any(), any(), any(), any(), null) } returns
                financial(false, "payment_correction_period_closed")

            r.model.confirmCorrection()
            runCurrent()

            assertNotNull(r.state.correctionFlow)
            assertFalse(r.state.correctionFlow!!.askPin)
            assertEquals(listOf(r.errorText("payment_correction_period_closed")), r.toastTexts())
        }

    @Test
    fun withTheOptionOffTheConfirmButtonAsksForThePin() =
        runTest {
            val r = start(enabled = false)

            r.model.confirmCorrection()
            runCurrent()

            assertTrue(r.state.correctionFlow!!.askPin)
            coVerify(exactly = 0) { r.engine.correctPayment(any(), any(), any(), any(), any()) }
        }
}
