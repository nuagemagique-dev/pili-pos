package dev.nuagemagique.pilipos.feature.checkout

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
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/**
 * "Encaisser" lies under the finger that just tapped "PAYER" on the order screen, or "Encaisser" for the part before:
 * the second half of a double tap records no payment, a deliberate tap does.
 */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class CheckoutDoubleTapTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()
    private var now = 5_000L

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private suspend fun TestScope.table(startOnDishes: Boolean = false): CheckoutRig {
        val f = checkoutFixture(tmp.root, 2_000L)
        coEvery { f.engine.checkout(any(), any(), any()) } returns sale()
        return startCheckout(f, context, startOnDishes = startOnDishes, uptime = { now })
    }

    private fun CheckoutRig.sales(count: Int) = coVerify(exactly = count) { f.engine.checkout(any(), any(), any()) }

    @Test
    fun theSecondHalfOfADoubleTapOnPayerTakesNoPayment() =
        runTest {
            val r = table()

            now += 300
            r.model.validate()
            runCurrent()
            assertEquals(CheckoutStep.PAY, r.state.step)
            r.sales(0)

            now += 700
            r.model.validate()
            runCurrent()
            r.sales(1)
        }

    @Test
    fun aDoubleTapOnOnePartDoesNotTakeTheNextOne() =
        runTest {
            val r = table()
            r.model.selectSplit(2)
            runCurrent()
            now += 1_000
            r.model.validate()
            runCurrent()
            assertEquals(1, r.state.taken.size)

            now += 300
            r.model.validate()
            runCurrent()
            assertEquals(1, r.state.taken.size)
            r.sales(0)

            now += 700
            r.model.validate()
            runCurrent()
            r.sales(1)
        }
}
