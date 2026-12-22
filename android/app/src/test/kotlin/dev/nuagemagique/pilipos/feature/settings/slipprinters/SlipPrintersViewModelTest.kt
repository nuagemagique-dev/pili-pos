package dev.nuagemagique.pilipos.feature.settings.slipprinters

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.feature.settings.SettingsEnv
import dev.nuagemagique.pilipos.feature.settings.admin
import dev.nuagemagique.pilipos.feature.settings.cashier
import dev.nuagemagique.pilipos.feature.settings.openEngine
import dev.nuagemagique.pilipos.feature.settings.settingsEnv
import dev.nuagemagique.pilipos.feature.settings.settingsFixture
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
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import uniffi.pos_ffi.SlipLanguage
import uniffi.pos_ffi.SlipPrinter
import uniffi.pos_ffi.SlipPrinterStatus
import uniffi.pos_ffi.SlipPrinters
import uniffi.pos_ffi.SlipRoute
import uniffi.pos_ffi.User

/** The bar / kitchen printers panel model (`SlipPrintersSettings.vue`): load, edit the draft, save. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class SlipPrintersViewModelTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()

    private val two =
        SlipPrinters(
            printers =
                listOf(
                    SlipPrinter(1, "Bar", "10.0.0.1", PAPER_WIDE, SlipLanguage.TICKET),
                    SlipPrinter(2, "Sushi", "10.0.0.2", PAPER_WIDE, SlipLanguage.BOTH),
                ),
            categories = listOf(SlipRoute(5, 2)),
            products = listOf(SlipRoute(70, 2)),
        )

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private class Rig(
        val env: SettingsEnv,
        val model: SlipPrintersViewModel,
    ) {
        val state get() = model.state.value
        val engine get() = env.f.engine
    }

    private suspend fun TestScope.start(who: User = admin): Rig {
        val f = settingsFixture(tmp.root)
        coEvery { f.engine.getSlipPrinters() } returns two
        coEvery { f.engine.getCategories(any()) } returns emptyList()
        coEvery { f.engine.checkSlipPrinters() } returns
            listOf(SlipPrinterStatus(1, "Bar", true), SlipPrinterStatus(2, "Sushi", false))
        coEvery { f.engine.setSlipPrinters(any()) } answers { firstArg() }
        val env = settingsEnv(f, context)
        openEngine(env)
        with(env) { loginAs(who) }
        val model = SlipPrintersViewModel(env.entry)
        runCurrent()
        return Rig(env, model)
    }

    @Test
    fun aManagerSeesThePrintersAndWhichOneAnswers() =
        runTest {
            val r = start()

            assertEquals(two, r.state.draft)
            assertEquals(mapOf(1L to true, 2L to false), r.state.connected)
            assertFalse(r.state.dirty)
        }

    @Test
    fun aCashierLoadsNothing() =
        runTest {
            val r = start(who = cashier)

            assertNull(r.state.stored)
            coVerify(exactly = 0) { r.engine.getSlipPrinters() }
        }

    @Test
    fun addingAsksTheNameThenTheAddressAndSaves() =
        runTest {
            val r = start()

            r.model.startAdd()
            r.model.confirmEntry("Chaud")
            assertTrue(r.state.entry?.address == true)
            r.model.confirmEntry("10.0.0.3")
            r.model.save()
            runCurrent()

            val added = SlipPrinter(3, "Chaud", "10.0.0.3", PAPER_WIDE, SlipLanguage.BOTH)
            coVerify(exactly = 1) { r.engine.setSlipPrinters(two.copy(printers = two.printers + added)) }
            assertTrue(r.state.saved)
            assertFalse(r.state.dirty)
        }

    @Test
    fun removingAPrinterDropsItsRoutes() =
        runTest {
            val r = start()

            r.model.remove(2)

            assertEquals(SlipPrinters(two.printers.take(1), emptyList(), emptyList()), r.state.draft)
        }

    @Test
    fun aTapGoesThroughTheLanguagesAndThePapers() =
        runTest {
            val r = start()
            val sushi = { r.state.draft.printers.last() }

            val languages =
                List(3) {
                    r.model.nextLanguage(2)
                    sushi().language
                }
            assertEquals(listOf(SlipLanguage.CHINESE, SlipLanguage.TICKET, SlipLanguage.BOTH), languages)
            r.model.togglePaper(2)
            assertEquals(PAPER_NARROW, sushi().paperMm)
        }

    @Test
    fun aCategoryAndAProductGoToTheChosenPrinter() =
        runTest {
            val r = start()

            r.model.setCategory(5, 1)
            r.model.setProduct(70, null)

            assertEquals(1L, r.state.draft.categoryPrinter(5))
            assertEquals(1L, r.state.draft.categoryPrinter(99))
            assertNull(r.state.draft.products.routeOf(70))
        }
}
