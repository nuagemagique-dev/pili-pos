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
import uniffi.pos_ffi.MenuItem
import uniffi.pos_ffi.QuickNotes
import uniffi.pos_ffi.SlipOutcome
import uniffi.pos_ffi.VatCode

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

    private suspend fun TestScope.ready(
        line: CartLine,
        menu: List<MenuItem> = emptyList(),
    ): OrderRig {
        val w = OrderWorld(cart = listOf(line))
        val f = orderFixture(tmp.root, w)
        coEvery { f.engine.getMenuItems(null, any()) } returns menu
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
    fun aDrinkGetsNoKitchenNoteButItsFreeNoteStays() =
        runTest {
            val r =
                ready(
                    cartLine(1, 20, "Cola", unsent = 1).copy(vatCode = VatCode.C),
                    menu = listOf(menuItem(20, 2, "Cola").copy(vatCode = VatCode.A)),
                )

            assertEquals(setOf(20L), r.state.cart.noKitchen)
            r.model.toggleQuickNote(1, "a")
            runCurrent()
            coVerify(exactly = 0) { r.f.engine.setLineNote(any(), any()) }

            r.model.askNote(1)
            runCurrent()
            assertEquals(emptyList<String>(), (r.state.dialog as OrderDialog.Note).chips)
            r.model.saveNote("sans glaçons")
            runCurrent()
            assertEquals("sans glaçons", r.state.cart.rows.single().line.kitchenNote)
        }

    @Test
    fun theDrinksAreFoundByTheMenuDataAndNotByTheirNames() {
        val menu =
            listOf(
                menuItem(1, 1, "Maki").copy(kitchenPrinter = true),
                menuItem(2, 1, "Cola").copy(kitchenPrinter = true, vatCode = VatCode.A),
                menuItem(3, 1, "Thé").copy(kitchenPrinter = false),
            )

        assertEquals(setOf(2L, 3L), noKitchenIds(menu))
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
