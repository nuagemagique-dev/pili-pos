package dev.nuagemagique.pilipos.feature.reports

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import io.mockk.coEvery
import io.mockk.coVerify
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import uniffi.pos_ffi.RequestedMedium

/**
 * The buttons of the reports screen that sign and lie where the button before them was: the second half of a double tap
 * signs nothing, a deliberate tap does.
 */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class ReportsDoubleTapTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()
    private var now = 5_000L

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private fun TestScope.fixture() = reportsFixture(tmp.root)

    @Test
    fun aDoubleTapOnTheZButtonOnlyArmsIt() =
        runTest {
            val f = fixture()
            coEvery { f.engine.generateZReport(OPERATOR_INSZ) } returns reportResult(reportNo = 3L, type = "Z")
            val r = startReports(f, context, uptime = { now })

            r.model.generateZ()
            runCurrent()
            now += 300
            r.model.generateZ()
            runCurrent()
            assertTrue(r.state.day.zArmed)
            coVerify(exactly = 0) { f.engine.generateZReport(any()) }

            now += 700
            r.model.generateZ()
            runCurrent()
            coVerify(exactly = 1) { f.engine.generateZReport(OPERATOR_INSZ) }
        }

    @Test
    fun aDoubleTapOnTheRefundButtonDoesNotConfirmTheRefund() =
        runTest {
            val f = fixture()
            coEvery { f.engine.listOrderLines(50L) } returns listOf(orderLine(id = 1L, quantity = 1))
            coEvery { f.engine.refundCheckout(any(), any(), any(), any()) } returns checkoutResult()
            val r = startReports(f, context, uptime = { now })
            r.model.openRefund(refundable(5L, orderId = 50L))
            runCurrent()
            r.model.toggleRefundLine(1L)

            r.model.goToRefundDelivery()
            now += 300
            r.model.refund(delivery(RequestedMedium.PAPER))
            runCurrent()
            assertEquals(RefundStep.DELIVERY, r.state.refundFlow?.step)
            coVerify(exactly = 0) { f.engine.refundCheckout(any(), any(), any(), any()) }

            now += 700
            r.model.refund(delivery(RequestedMedium.PAPER))
            runCurrent()
            coVerify(exactly = 1) { f.engine.refundCheckout(any(), any(), any(), any()) }
        }
}
