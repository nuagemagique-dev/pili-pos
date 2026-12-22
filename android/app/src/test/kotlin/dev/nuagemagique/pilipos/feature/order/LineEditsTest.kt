package dev.nuagemagique.pilipos.feature.order

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.ui.components.GIFT_VOUCHER_DEPARTMENT
import dev.nuagemagique.pilipos.ui.feedback.ToastVariant
import io.mockk.coEvery
import io.mockk.coVerify
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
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
import uniffi.pos_ffi.AddOrderLineInput
import uniffi.pos_ffi.AddWithModifiersInput
import uniffi.pos_ffi.CartLine
import uniffi.pos_ffi.CartPriceChange
import uniffi.pos_ffi.PosException
import uniffi.pos_ffi.SlipOutcome

private const val TWO_MISO_ONE_TOFU =
    """[{"id":7,"name":"Miso","price_cents":0,"quantity":2},{"id":8,"name":"Tofu","price_cents":100}]"""

/** "Annuler" after a removal and "Modifier" on a line with options ([LineEdits]). */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class LineEditsTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private val change = CartPriceChange("TILL-FREE-LINE", "Offert", "LINE", -650)

    private suspend fun TestScope.ready(vararg cart: CartLine): OrderRig {
        val w = OrderWorld(cart = cart.toList())
        val menu = listOf(menuItem(10, 1, "Maki saumon", 650), menuItem(18, 1, "Supplément", 0, openPrice = true))
        val f = orderFixture(tmp.root, w)
        coEvery { f.engine.getMenuItems(null, any()) } returns menu
        coEvery { f.engine.removeOrderLine(any()) } answers { w.cart = w.cart.filter { it.id != firstArg<Long>() } }
        coEvery { f.engine.addOrderLine(any()) } returns orderLine(10)
        coEvery { f.engine.addOrderLineWithModifiers(any()) } returns orderLine(10)
        coEvery { f.engine.changeLineModifiers(any(), any()) } returns orderLine(10)
        coEvery { f.engine.setLineNote(any(), any()) } returns SlipOutcome.NOTHING_TO_PRINT
        val r = startOrder(f, w, context)
        r.login()
        runCurrent()
        return r
    }

    private suspend fun TestScope.undo(r: OrderRig) {
        r.lastToast().action!!.run()
        runCurrent()
    }

    @Test
    fun aRemovedLineCanBeOrderedAgainForFiveSeconds() =
        runTest {
            val r = ready(cartLine(1, 10, "Maki saumon", quantity = 2, unsent = 2))

            r.model.removeLine(1)
            runCurrent()

            assertEquals("2 × Maki saumon supprimé", r.lastToast().message)
            assertEquals("Annuler", r.lastToast().action?.label)
            undo(r)
            coVerify(exactly = 1) { r.f.engine.addOrderLine(AddOrderLineInput(ORDER_ID, 10L, 2, null, null)) }
            coVerify(exactly = 0) { r.f.engine.setLineNote(any(), any()) }
        }

    @Test
    fun theOfferGoesAwayAfterFiveSeconds() =
        runTest {
            val r = ready(cartLine(1, 10, "Maki saumon", unsent = 1))
            r.model.removeLine(1)
            runCurrent()

            advanceTimeBy(REMOVE_UNDO_TTL_MS + 1)

            assertTrue(r.toasts.toasts.value.isEmpty())
        }

    @Test
    fun theOptionsAndTheNoteComeBackWithTheLine() =
        runTest {
            val r = ready(cartLine(1, 10, "Menu", unsent = 1, modifiersJson = TWO_MISO_ONE_TOFU, kitchenNote = "Bien cuit"))
            r.model.removeLine(1)
            runCurrent()

            undo(r)

            coVerify { r.f.engine.addOrderLineWithModifiers(AddWithModifiersInput(ORDER_ID, 10L, 1, listOf(7L, 7L, 8L))) }
            coVerify { r.f.engine.setLineNote(99L, "Bien cuit") }
        }

    @Test
    fun aFreePriceComesBackAsItWasTyped() =
        runTest {
            val r = ready(cartLine(1, 18, "Supplément", unitPriceCents = 70, unsent = 1))
            r.model.removeLine(1)
            runCurrent()

            undo(r)

            coVerify { r.f.engine.addOrderLine(AddOrderLineInput(ORDER_ID, 18L, 1, null, 70L)) }
        }

    @Test
    fun aLineTheKitchenHasSaysSo() =
        runTest {
            val r = ready(cartLine(1, 10, "Maki saumon", unsent = 0))

            r.model.removeLine(1)
            runCurrent()

            assertEquals("1 × Maki saumon supprimé · déjà envoyé en cuisine", r.lastToast().message)
        }

    @Test
    fun whatTheTillCannotOrderAgainAsItWasOffersNoUndo() =
        runTest {
            val r =
                ready(
                    cartLine(1, 10, "En ligne", online = true),
                    cartLine(2, 10, "Remisé", priceChanges = listOf(change)),
                    cartLine(3, 10, "Option de bol", bowlLineId = 9L),
                    cartLine(4, 10, "Bon", unsent = 1).copy(departmentId = GIFT_VOUCHER_DEPARTMENT),
                    cartLine(5, 10, "Pesé", unsent = 1).copy(weightGrams = 250L),
                )

            (1L..5L).forEach { r.model.removeLine(it) }
            runCurrent()

            coVerify(exactly = 5) { r.f.engine.removeOrderLine(any()) }
            assertTrue(r.toasts.toasts.value.isEmpty())
        }

    @Test
    fun aRefusedRemovalOffersNoUndo() =
        runTest {
            val r = ready(cartLine(1, 10, "Maki saumon"))
            coEvery { r.f.engine.removeOrderLine(any()) } throws PosException.Coded("order_not_open", emptyMap())

            r.model.removeLine(1)
            runCurrent()

            assertEquals(ToastVariant.Error, r.lastToast().variant)
            assertNull(r.lastToast().action)
        }

    @Test
    fun onAnotherOrderTheUndoAddsNothing() =
        runTest {
            val r = ready(cartLine(1, 10, "Maki saumon", unsent = 1))
            r.model.removeLine(1)
            runCurrent()
            val undo = r.lastToast().action!!
            r.order.loadOrder(3L)
            runCurrent()

            undo.run()
            runCurrent()

            coVerify(exactly = 0) { r.f.engine.addOrderLine(any()) }
        }

    @Test
    fun aProductNoLongerOnSaleSaysSo() =
        runTest {
            val r = ready(cartLine(1, 77, "Ancien plat", unsent = 1))
            r.model.removeLine(1)
            runCurrent()

            undo(r)

            assertEquals(ToastVariant.Error, r.lastToast().variant)
            coVerify(exactly = 0) { r.f.engine.addOrderLine(any()) }
        }

    @Test
    fun modifierOpensTheOptionsOfTheLineAndTheEngineChangesThem() =
        runTest {
            val r = ready(cartLine(1, 10, "Menu", quantity = 2, modifiersJson = TWO_MISO_ONE_TOFU))
            val groups = listOf(group(1, "Soupes", 3, 3, modifier(7, "Miso"), modifier(8, "Tofu")))
            coEvery { r.f.engine.getItemModifiers(10L, any()) } returns groups
            assertTrue(r.state.cart.rows.first().canEditOptions)

            r.model.askOptions(1)
            runCurrent()

            val dialog = r.state.dialog as OrderDialog.Modifiers
            assertEquals(1L, dialog.changes?.id)
            assertEquals(groups, dialog.groups)

            r.model.confirmModifiers(listOf(7L, 8L, 8L))
            runCurrent()

            coVerify(exactly = 1) { r.f.engine.changeLineModifiers(1L, listOf(7L, 8L, 8L)) }
            coVerify(exactly = 0) { r.f.engine.addOrderLineWithModifiers(any()) }
            assertEquals(OrderDialog.None, r.state.dialog)
        }

    @Test
    fun modifierIsOnlyOnALineWithOptionsTheTillMayChange() {
        assertTrue(canEditOptions(cartLine(1, 10, "Menu", modifiersJson = TWO_MISO_ONE_TOFU)))
        assertFalse(canEditOptions(cartLine(1, 10, "Maki")))
        assertFalse(canEditOptions(cartLine(1, 10, "En ligne", modifiersJson = TWO_MISO_ONE_TOFU, online = true)))
        assertFalse(canEditOptions(cartLine(1, 10, "Remisé", modifiersJson = TWO_MISO_ONE_TOFU, priceChanges = listOf(change))))
    }

    @Test
    fun theRecordedOptionsAreReadWithTheirQuantity() {
        assertEquals(listOf(7L, 7L, 8L), lineOptionIds(TWO_MISO_ONE_TOFU))
        assertEquals(emptyList<Long>(), lineOptionIds("[\"Sans wasabi\"]"))
        assertEquals(emptyList<Long>(), lineOptionIds(null))
        assertEquals(emptyList<Long>(), lineOptionIds("not json"))
    }
}
