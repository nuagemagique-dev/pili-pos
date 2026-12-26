package dev.nuagemagique.pilipos.feature.order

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
import uniffi.pos_ffi.CartLine
import uniffi.pos_ffi.QuickNotes
import uniffi.pos_ffi.SlipOutcome

/** The quick note chips under the selected cart line, from the tap to the engine. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class QuickNoteFlowTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private suspend fun TestScope.ready(line: CartLine): OrderRig {
        val w = OrderWorld(cart = listOf(line))
        val f = orderFixture(tmp.root, w)
        coEvery { f.engine.getQuickNotes() } returns QuickNotes(listOf("a", "b", "c", "d", "e", "f"))
        coEvery { f.engine.setLineNote(any(), any()) } answers {
            w.cart = w.cart.map { it.copy(kitchenNote = secondArg()) }
            SlipOutcome.NOTHING_TO_PRINT
        }
        val r = startOrder(f, w, context)
        r.login()
        runCurrent()
        return r
    }

    @Test
    fun theCartOffersTheFirstFiveQuickNotes() =
        runTest {
            val r = ready(cartLine(1, 10, "Maki", unsent = 1))

            assertEquals(listOf("a", "b", "c", "d", "e"), r.state.cart.quickNotes)
        }

    @Test
    fun quickTapsAddUpAndASecondTapTakesTheNoteOff() =
        runTest {
            val r = ready(cartLine(1, 10, "Maki", unsent = 1))

            r.model.toggleQuickNote(1, "a")
            r.model.toggleQuickNote(1, "b")
            r.model.toggleQuickNote(1, "a")
            runCurrent()

            assertEquals("b", r.state.cart.rows.single().line.kitchenNote)
            r.model.toggleQuickNote(1, "b")
            runCurrent()
            assertEquals(null, r.state.cart.rows.single().line.kitchenNote)
        }

    @Test
    fun aLineTheKitchenHasIsLeftToTheDialog() =
        runTest {
            val r = ready(cartLine(1, 10, "Maki", quantity = 2, unsent = 1))

            r.model.toggleQuickNote(1, "a")
            r.model.toggleQuickNote(9, "a")
            runCurrent()

            coVerify(exactly = 0) { r.f.engine.setLineNote(any(), any()) }
        }
}
