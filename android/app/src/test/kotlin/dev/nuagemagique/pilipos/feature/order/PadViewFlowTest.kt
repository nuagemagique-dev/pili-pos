package dev.nuagemagique.pilipos.feature.order

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.ui.state.EventFeed
import io.mockk.coEvery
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

/** What the middle of the order screen shows as the code pad opens, takes a letter, adds a dish and closes. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class PadViewFlowTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private val maki = menuItem(10, 1, "Maki saumon", 650, code = "A1")
    private val thon = menuItem(11, 1, "Maki thon", 650, code = "A2")
    private val cola = menuItem(20, 2, "Cola", 300, code = "B1")

    private fun world(vararg favourites: uniffi.pos_ffi.MenuItem) =
        OrderWorld(items = mapOf(1L to listOf(maki, thon), 2L to listOf(cola)), favourites = favourites.toList())

    private suspend fun TestScope.ready(
        world: OrderWorld,
        padOpen: Boolean = true,
    ): OrderRig {
        val f = orderFixture(tmp.root, world)
        coEvery { f.engine.getMenuItems(null, any()) } answers { world.items.values.flatten() }
        coEvery { f.engine.addOrderLine(any()) } returns orderLine(10)
        val r = startOrder(f, world, context)
        r.login()
        runCurrent()
        if (padOpen) {
            r.model.codePad.toggle()
            runCurrent()
        }
        return r
    }

    private val OrderRig.view get() = state.menu.selectedCategoryId
    private val OrderRig.shown get() = state.menu.items.map { it.id }

    @Test
    fun thePadOpensOnTheFavouritesWhateverTheTab() =
        runTest {
            val r = ready(world(cola), padOpen = false)
            r.model.selectCategory(1L)
            runCurrent()

            r.model.codePad.toggle()
            runCurrent()

            assertEquals(FAVOURITES_TAB, r.view)
            assertEquals(listOf(20L), r.shown)
        }

    @Test
    fun withoutFavouritesItOpensOnTheWholeMenuAndClosesOnTheFirstTab() =
        runTest {
            val r = ready(world())
            assertEquals(WHOLE_MENU_TAB, r.view)
            assertEquals(emptyList<Long>(), r.shown)

            r.model.codePad.toggle()
            runCurrent()

            assertEquals(1L, r.view)
            assertEquals(listOf(10L, 11L), r.shown)
        }

    @Test
    fun aCategoryOpenedFromTheWholeMenuShowsItsDishesAtOnceAndStaysAfterThePadCloses() =
        runTest {
            val r = ready(world(cola))
            r.model.selectCategory(WHOLE_MENU_TAB)
            runCurrent()

            r.model.selectCategory(1L)
            assertEquals("before the engine answered", listOf(10L, 11L), r.shown)
            runCurrent()
            assertEquals(listOf(10L, 11L), r.shown)

            r.model.codePad.toggle()
            runCurrent()
            assertEquals(1L, r.view)
        }

    @Test
    fun theDishAddedByOkAndTheEmptiedFieldGoBackToTheViewBefore() =
        runTest {
            val r = ready(world(cola))
            for (view in listOf(FAVOURITES_TAB, WHOLE_MENU_TAB)) {
                r.model.selectCategory(view)
                runCurrent()

                r.model.codePad.type("A")
                assertEquals(listOf(maki, thon), r.state.menu.codePad.results)
                assertEquals("A", r.state.menu.codePad.typedLetter)
                r.model.codePad.backspace()
                assertEquals(null, r.state.menu.codePad.results)
                assertEquals(view, r.view)

                "A1".forEach { r.model.codePad.type(it.toString()) }
                r.model.codePad.submit()
                runCurrent()
                assertEquals(null, r.state.menu.codePad.results)
                assertEquals(null, r.state.menu.codePad.typedLetter)
                assertEquals(view, r.view)
            }
        }

    @Test
    fun aViewTappedOverTheResultsLeavesTheCodeAndKeepsTheQuantity() =
        runTest {
            val r = ready(world(cola))
            r.model.codePad.type("A")
            r.model.selectCategory(WHOLE_MENU_TAB)
            runCurrent()
            assertEquals("", r.state.menu.codePad.text)
            assertEquals(WHOLE_MENU_TAB, r.view)

            "3*".forEach { r.model.codePad.type(it.toString()) }
            r.model.selectCategory(1L)
            runCurrent()
            assertEquals("3*", r.state.menu.codePad.text)
            assertEquals(3, r.state.menu.codePad.quantity)
        }

    @Test
    fun aMenuReadAgainKeepsTheWholeMenuAndFavouritesThatEmptyOutLeaveForIt() =
        runTest {
            val world = world(cola)
            val r = ready(world)
            val feed = EventFeed(r.f)
            r.model.selectCategory(WHOLE_MENU_TAB)
            feed.send(menuReload())
            runCurrent()
            assertEquals(WHOLE_MENU_TAB, r.view)

            r.model.selectCategory(FAVOURITES_TAB)
            runCurrent()
            world.favourites = emptyList()
            r.model.selectCategory(FAVOURITES_TAB)
            runCurrent()
            assertEquals(WHOLE_MENU_TAB, r.view)
            assertEquals(emptyList<Long>(), r.shown)
        }

    @Test
    fun aScreenThatStartsWithThePadOpenTakesTheSameView() =
        runTest {
            val world = world()
            val f = orderFixture(tmp.root, world)
            coEvery { f.engine.getMenuItems(null, any()) } answers { world.items.values.flatten() }
            val r = startOrder(f, world, context)
            r.settings.setCodePadOpen(true)
            r.login()
            r.settings.setCodePadOpen(true)
            runCurrent()

            assertTrue(r.state.menu.codePad.open)
            assertEquals(WHOLE_MENU_TAB, r.view)
        }

    @Test
    fun aProductMarkedSoldOutIsMarkedInTheResultsOfItsLetterToo() =
        runTest {
            val world = world(cola)
            val r = ready(world)
            coEvery { r.f.engine.setSoldOut(10L, true, "fr") } answers
                {
                    world.items = mapOf(1L to listOf(maki.copy(soldOut = true), thon), 2L to listOf(cola))
                    listOf(soldOutItem(10, "Maki saumon"))
                }
            r.model.codePad.type("A")

            r.model.setAvailability(10, SoldOutChoice.DAY)
            runCurrent()

            assertEquals(listOf(true, false), r.state.menu.codePad.results?.map { it.soldOut })
        }
}
