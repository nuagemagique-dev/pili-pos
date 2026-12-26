package dev.nuagemagique.pilipos.feature.order

import android.content.Context
import androidx.compose.foundation.layout.Box
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import dev.nuagemagique.pilipos.ui.components.GIFT_VOUCHER_DEPARTMENT
import dev.nuagemagique.pilipos.ui.feedback.ToastVariant
import dev.nuagemagique.pilipos.ui.text.ProvideUiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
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
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.pos_ffi.AddOrderLineInput
import uniffi.pos_ffi.AddWithModifiersInput
import uniffi.pos_ffi.CartLine
import uniffi.pos_ffi.MenuItem
import uniffi.pos_ffi.PosException
import uniffi.pos_ffi.VatCode

private const val MISO = """[{"id":7,"name":"Miso","price_cents":0}]"""

private fun drink(
    id: Long,
    quantity: Int,
    unsent: Long = 0,
) = cartLine(id, 20, "Cola", quantity = quantity, unsent = unsent).copy(vatCode = VatCode.A)

/** "Remettre une tournée": which products come back, and what goes to the engine. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class RoundFlowTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()
    private val sale =
        listOf(
            menuItem(10, 1, "Maki saumon", 650),
            menuItem(20, 2, "Cola", 300),
            menuItem(18, 1, "Supplément", 0, openPrice = true),
        )

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private suspend fun TestScope.ready(
        vararg cart: CartLine,
        menu: List<MenuItem> = sale,
    ): OrderRig {
        val f = orderFixture(tmp.root, OrderWorld(cart = cart.toList()))
        coEvery { f.engine.getMenuItems(null, any()) } returns menu
        coEvery { f.engine.addOrderLine(any()) } returns orderLine(10)
        coEvery { f.engine.addOrderLineWithModifiers(any()) } returns orderLine(10)
        val r = startOrder(f, OrderWorld(cart = cart.toList()), context)
        r.login()
        runCurrent()
        return r
    }

    @Test
    fun theSentUnitsOfAProductAddUpAndTheDrinksComeFirst() {
        val rows = roundRows(listOf(cartLine(1, 10, "Maki", quantity = 2), drink(2, 3, unsent = 1), drink(3, 1)), sale)

        assertEquals(listOf("Cola" to 3, "Maki saumon" to 2), rows.map { it.item?.name to it.sent })
        assertEquals(listOf(true, false), rows.map { it.drink })
    }

    @Test
    fun otherOptionsOrAnotherTypedPriceAreAnotherRow() {
        val lines =
            listOf(
                cartLine(1, 10, "Maki"),
                cartLine(2, 10, "Maki", modifiersJson = MISO),
                cartLine(3, 18, "Supplément", unitPriceCents = 70),
                cartLine(4, 18, "Supplément", unitPriceCents = 90),
            )

        assertEquals(4, roundRows(lines, sale).size)
    }

    @Test
    fun whatCannotBeOrderedAgainIsLeftOut() {
        val lines =
            listOf(
                cartLine(1, 10, "Pas envoyé", quantity = 1, unsent = 1),
                cartLine(2, 10, "Pesé").copy(weightGrams = 250L),
                cartLine(3, 10, "Option de bol", bowlLineId = 2L),
                cartLine(4, 10, "Bon").copy(departmentId = GIFT_VOUCHER_DEPARTMENT),
                cartLine(5, 10, "En ligne", online = true),
            )

        assertTrue(roundRows(lines, sale).isEmpty())
        assertTrue(roundRows(listOf(drink(1, 1)), listOf(menuItem(20, 2, "Cola").copy(soldByWeight = true))).isEmpty())
    }

    @Test
    fun aSoldOutProductOrOneOffTheMenuStaysInSightBlocked() {
        val lines = listOf(drink(1, 2), cartLine(2, 77, "Ancien plat"), cartLine(3, 10, "Maki"))
        val menu = listOf(menuItem(20, 2, "Cola", soldOut = true), menuItem(10, 1, "Maki"))

        val blocks = roundRows(lines, menu).associate { it.line.name to it.block }

        assertEquals(mapOf("Cola" to RoundBlock.SOLD_OUT, "Ancien plat" to RoundBlock.OFF_MENU, "Maki" to null), blocks)
        val inactive = listOf(menuItem(20, 2, "Cola").copy(active = false))
        assertEquals(RoundBlock.OFF_MENU, roundRows(listOf(drink(1, 1)), inactive).single().block)
    }

    @Test
    fun theRoundIsAddedOnceAsNewLinesWithTheirOptionsAndNoNoteAndNothingIsSent() =
        runTest {
            val r =
                ready(
                    drink(1, 3),
                    cartLine(2, 10, "Maki", modifiersJson = MISO, kitchenNote = "sans wasabi"),
                    cartLine(3, 18, "Supplément", unitPriceCents = 70),
                )
            assertTrue(r.state.cart.canRepeat)
            r.model.askRound()
            runCurrent()

            r.model.confirmRound(listOf(3, 1, 2))
            r.model.confirmRound(listOf(3, 1, 2))
            runCurrent()

            coVerify(exactly = 1) { r.f.engine.addOrderLine(AddOrderLineInput(ORDER_ID, 20L, 3, null, null)) }
            coVerify(exactly = 1) { r.f.engine.addOrderLineWithModifiers(AddWithModifiersInput(ORDER_ID, 10L, 1, listOf(7L))) }
            coVerify(exactly = 1) { r.f.engine.addOrderLine(AddOrderLineInput(ORDER_ID, 18L, 2, null, 70L)) }
            coVerify(exactly = 0) { r.f.engine.setLineNote(any(), any()) }
            coVerify(exactly = 0) { r.f.engine.leaveOrder(any(), any()) }
            assertEquals(OrderDialog.None, r.state.dialog)
        }

    @Test
    fun everyRefusedProductIsNamedWithItsReasonAndTheOthersStillGoIn() =
        runTest {
            val r = ready(drink(1, 1), cartLine(2, 10, "Maki"), cartLine(3, 10, "Ramen", modifiersJson = MISO))
            coEvery { r.f.engine.addOrderLine(match { it.menuItemId == 20L }) } throws
                PosException.Coded("product_sold_out", emptyMap())
            coEvery { r.f.engine.addOrderLineWithModifiers(any()) } throws
                PosException.Coded("modifier_unknown", mapOf("modifier" to "7"))
            r.model.askRound()
            runCurrent()

            r.model.confirmRound(listOf(1, 1, 1))
            runCurrent()

            coVerify(exactly = 1) { r.f.engine.addOrderLine(AddOrderLineInput(ORDER_ID, 10L, 1, null, null)) }
            // One message in the cart, no toast over the categories and the dishes.
            assertEquals(listOf("Cola : épuisé", "Ramen : option qui n’existe plus"), r.state.cart.roundRefused)
            assertTrue(r.toasts.toasts.value.isEmpty())

            r.model.dismissRoundRefused()
            runCurrent()
            assertTrue(r.state.cart.roundRefused.isEmpty())
        }

    @Test
    fun aBlockedRowIsNeverOrdered() =
        runTest {
            val r = ready(drink(1, 1), menu = listOf(menuItem(20, 2, "Cola", soldOut = true)))
            r.model.askRound()
            runCurrent()

            r.model.confirmRound(listOf(1))
            runCurrent()

            coVerify(exactly = 0) { r.f.engine.addOrderLine(any()) }
        }

    @Test
    fun whenNothingCanBeListedAToastSaysSo() =
        runTest {
            val r = ready(drink(1, 1), menu = listOf(menuItem(20, 2, "Cola").copy(soldByWeight = true)))

            r.model.askRound()
            runCurrent()

            assertEquals(OrderDialog.None, r.state.dialog)
            assertEquals(ToastVariant.Warning, r.lastToast().variant)
        }

    @Test
    fun aTableThatGotNothingYetHasNoRound() =
        runTest {
            val r = ready(drink(1, 1, unsent = 1))

            assertFalse(r.state.cart.canRepeat)
        }
}

/** The dialog of the round: the drinks are ready, − and + change each row, one button adds it all. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-mdpi")
class RoundDialogTest {
    @get:Rule
    val compose = createComposeRule()

    private val rows =
        roundRows(
            listOf(drink(1, 2), cartLine(2, 10, "Maki saumon", quantity = 4)),
            listOf(menuItem(20, 2, "Cola"), menuItem(10, 1, "Maki saumon")),
        )
    private val confirmed = mutableListOf<List<Int>>()

    private fun show(rows: List<RoundRow> = this.rows) {
        compose.setContent {
            PiliTheme {
                ProvideUiText(AppLanguage.FR, I18nTestSupport.catalog()) {
                    Box { RoundDialog(rows, AppLanguage.FR, onConfirm = { confirmed += it }, onCancel = {}) }
                }
            }
        }
    }

    @Test
    fun theDrinksAreReadyAndTheDishesAreAddedByHand() {
        show()

        compose.onNodeWithTag("round_qty_0").assertTextEquals("2")
        compose.onNodeWithTag("round_qty_1").assertTextEquals("0")
        compose.onNodeWithTag("round_minus_1").assertIsNotEnabled()
        compose.onNodeWithTag("round_plus_1").performClick()
        compose.onNodeWithTag("round_minus_0").performClick()
        compose.onNodeWithTag("round_confirm").assertTextEquals("Ajouter (2)").performClick()

        assertEquals(listOf(listOf(1, 1)), confirmed)
    }

    @Test
    fun aSoldOutProductIsShownWithoutAWayToPickIt() {
        show(roundRows(listOf(drink(1, 2)), listOf(menuItem(20, 2, "Cola", soldOut = true))))

        compose.onNodeWithTag("round_blocked_0").assertTextEquals("Épuisé")
        compose.onNodeWithTag("round_plus_0").assertDoesNotExist()
        compose.onNodeWithTag("round_confirm").assertIsNotEnabled()
    }

    @Test
    fun theMessageOfTheRoundLeavesWithATap() {
        var seen = 0
        compose.setContent {
            PiliTheme {
                ProvideUiText(AppLanguage.FR, I18nTestSupport.catalog()) {
                    RoundRefused(listOf("Maki Avocat : épuisé")) { seen++ }
                }
            }
        }

        compose.onNodeWithTag("round_refused_0", useUnmergedTree = true).assertTextEquals("Maki Avocat : épuisé")
        compose.onNodeWithTag("round_refused").performClick()
        assertEquals(1, seen)
    }

    @Test
    fun anEmptyRoundCannotBeAdded() {
        show()

        repeat(2) { compose.onNodeWithTag("round_minus_0").performClick() }

        compose.onNodeWithTag("round_confirm").assertIsNotEnabled()
    }
}
