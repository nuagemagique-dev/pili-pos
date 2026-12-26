package dev.nuagemagique.pilipos.ui.scaffold

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.ui.state.Lesson
import dev.nuagemagique.pilipos.ui.state.LessonStore
import dev.nuagemagique.pilipos.ui.state.ServiceAct
import io.mockk.coEvery
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import uniffi.pos_ffi.CartLine
import uniffi.pos_ffi.LeaveReason
import uniffi.pos_ffi.PosException
import uniffi.pos_ffi.SlipOutcome
import uniffi.pos_ffi.VatCode

private const val ORDER_ID = 7L

/** The lesson "Premier service" over the real order store: an exercise is ticked by what the till did, nothing else. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class LessonStoreTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()

    private class Rig(
        val scaffold: ScaffoldRig,
        val acts: List<ServiceAct>,
    ) {
        val lesson: LessonStore = scaffold.entry.lesson()
        val order = scaffold.order
        val engine = scaffold.f.engine
        val now: Lesson? get() = lesson.lesson.value
    }

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private suspend fun TestScope.start(training: Boolean = true): Rig {
        val f = scaffoldFixture(tmp.root)
        stubScaffold(f.engine, training = training)
        val scaffold = startScaffold(f, context, HeaderArea.ORDER)
        val acts = mutableListOf<ServiceAct>()
        backgroundScope.launch(start = CoroutineStart.UNDISPATCHED) { scaffold.order.acts.toList(acts) }
        coEvery { f.engine.removeOrderLine(any()) } returns Unit
        coEvery { f.engine.updateOrderLineQuantity(any(), any()) } returns Unit
        coEvery { f.engine.setLineNote(any(), any()) } returns SlipOutcome.NOTHING_TO_PRINT
        return Rig(scaffold, acts)
    }

    private fun line(
        quantity: Int,
        unsent: Long,
    ) = CartLine(
        id = 1L,
        orderId = ORDER_ID,
        menuItemId = 3L,
        quantity = quantity,
        unitPriceCents = 500L,
        vatCode = VatCode.B,
        name = "Maki",
        modifiersJson = null,
        createdAt = "2026-10-09T10:00:00",
        departmentId = "d",
        departmentName = "Dept",
        nameFr = null,
        nameZh = null,
        code = null,
        unsentQuantity = unsent,
        discountCents = 0L,
        priceChanges = emptyList(),
        kitchenNote = null,
    )

    private suspend fun Rig.open(
        cart: CartLine,
        table: Int? = 4,
    ) {
        coEvery { engine.listCartLines(ORDER_ID) } returns listOf(cart)
        scaffold.openOrder(order(ORDER_ID, table = table))
    }

    @Test
    fun theLessonOnlyStartsInTrainingModeAndGoesAwayWithIt() =
        runTest {
            val r = start(training = false)
            r.lesson.start()
            assertNull(r.now)

            coEvery { r.engine.setTrainingMode(any(), any()) } answers { firstArg() }
            r.scaffold.entry.settings().setTrainingMode(true, "1234")
            r.lesson.start()
            assertEquals(ServiceAct.TABLE_SENT, r.now?.current)

            r.lesson.leaveTraining()
            runCurrent()
            assertNull(r.now)
        }

    @Test
    fun aRefusalToLeaveTrainingKeepsTheLesson() =
        runTest {
            val r = start()
            r.lesson.start()
            coEvery { r.engine.setTrainingMode(false, null) } throws PosException.Coded("open_orders_training", emptyMap())

            val refusal = runCatching { r.lesson.leaveTraining() }.exceptionOrNull()

            assertNotNull(refusal)
            assertNotNull(r.now)
        }

    @Test
    fun aRoundSentFromATableTicksTheFirstExercise() =
        runTest {
            val r = start()
            r.lesson.start()
            r.open(line(quantity = 2, unsent = 2))

            r.order.leave(LeaveReason.SEND_TO_KITCHEN)
            runCurrent()

            assertEquals(setOf(ServiceAct.TABLE_SENT), r.now?.done)
            assertEquals(ServiceAct.NOTE_WRITTEN, r.now?.current)
        }

    @Test
    fun aRefusedRoundAnEmptyOneAndATakeawayTickNothing() =
        runTest {
            val r = start()
            r.open(line(quantity = 2, unsent = 0))
            r.order.leave(LeaveReason.NAVIGATE)
            r.open(line(quantity = 2, unsent = 2), table = null)
            r.order.leave(LeaveReason.SEND_TO_KITCHEN)
            r.open(line(quantity = 2, unsent = 2))
            coEvery { r.engine.leaveOrder(any(), any()) } throws PosException.Coded("fdm_down", emptyMap())
            runCatching { r.order.leave(LeaveReason.SEND_TO_KITCHEN) }
            runCurrent()

            assertEquals(emptyList<ServiceAct>(), r.acts)
        }

    @Test
    fun aNoteCountsAndAnErasedOneDoesNot() =
        runTest {
            val r = start()
            r.open(line(quantity = 1, unsent = 1))

            r.order.setLineNote(1L, " ")
            assertEquals(emptyList<ServiceAct>(), r.acts)
            r.order.setLineNote(1L, "sans wasabi")
            runCurrent()

            assertEquals(listOf(ServiceAct.NOTE_WRITTEN), r.acts)
        }

    @Test
    fun onlyADishTheKitchenAlreadyHasIsACorrection() =
        runTest {
            val r = start()
            r.open(line(quantity = 2, unsent = 2))
            r.order.removeLine(1L)
            r.open(line(quantity = 3, unsent = 1))
            r.order.updateQuantity(1L, 2)
            runCurrent()
            assertEquals(emptyList<ServiceAct>(), r.acts)

            r.order.updateQuantity(1L, 1)
            r.order.removeLine(1L)
            runCurrent()

            assertEquals(listOf(ServiceAct.SENT_DISH_REMOVED, ServiceAct.SENT_DISH_REMOVED), r.acts)
        }

    @Test
    fun aRefusedRemovalIsNoCorrection() =
        runTest {
            val r = start()
            r.open(line(quantity = 2, unsent = 0))
            coEvery { r.engine.removeOrderLine(any()) } throws PosException.Coded("refused", emptyMap())

            r.order.removeLine(1L)
            runCurrent()

            assertEquals(emptyList<ServiceAct>(), r.acts)
        }

    @Test
    fun anExerciseDoneBeforeItsTurnCountsAndTheLessonEndsAfterTheLast() =
        runTest {
            val r = start()
            r.lesson.start()

            r.order.noteSale(takeaway = true, separately = true)
            runCurrent()
            assertEquals(ServiceAct.TABLE_SENT, r.now?.current)
            repeat(3) { r.lesson.skip() }

            assertNull(r.now?.current)
            assertEquals(setOf(ServiceAct.TAKEAWAY_SOLD, ServiceAct.PAID_SEPARATELY), r.now?.done)
            r.lesson.skip()
            assertEquals(3, r.now?.skipped?.size)
            r.lesson.close()
            assertNull(r.now)
        }

    @Test
    fun quittingGoesToTheEndAndNothingIsTickedAfterIt() =
        runTest {
            val r = start()
            r.lesson.start()

            r.lesson.quit()
            r.order.noteSale(takeaway = true, separately = false)
            runCurrent()

            assertNotNull(r.now)
            assertNull(r.now?.current)
            assertEquals(emptySet<ServiceAct>(), r.now?.done)
        }
}
