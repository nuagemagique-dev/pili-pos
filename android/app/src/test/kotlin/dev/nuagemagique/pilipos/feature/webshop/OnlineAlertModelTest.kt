package dev.nuagemagique.pilipos.feature.webshop

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.ui.state.PosSettingsStore
import io.mockk.coEvery
import io.mockk.coVerify
import io.mockk.every
import io.mockk.mockk
import io.mockk.slot
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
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
import uniffi.pos_ffi.AcceptChoices
import uniffi.pos_ffi.AcceptFrom
import uniffi.pos_ffi.AcceptRequest
import uniffi.pos_ffi.Attention
import uniffi.pos_ffi.PosException
import uniffi.pos_ffi.User
import uniffi.pos_ffi.WebshopOrderSummary

/** The alert of a new online order: when it opens, which order it shows and what its buttons send. */
@OptIn(ExperimentalCoroutinesApi::class)
@Suppress("TooManyFunctions")
@RunWith(RobolectricTestRunner::class)
class OnlineAlertModelTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()
    private val training = MutableStateFlow(false)
    private var uptime = 0L

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private class Alert(
        val r: WebshopRig,
        val model: OnlineAlertModel,
    ) {
        val state get() = model.state.value
        val shown get() = state.order?.id
        val engine get() = r.f.engine
    }

    private suspend fun TestScope.alert(
        vararg orders: WebshopOrderSummary,
        popsUp: Boolean = true,
        user: User? = admin,
    ): Alert {
        val r = startWebshop(webshopFixture(tmp.root, orders.toList()), context)
        user?.let { r.login(it) }
        val settings = mockk<PosSettingsStore> { every { trainingMode } returns training }
        val model = OnlineAlertModel(r.store, r.session, settings, popsUp, r.clock) { uptime }
        runCurrent()
        uptime += ALERT_HOLD_MS
        return Alert(r, model)
    }

    /** Lets the action finish and the next tap count. */
    private fun TestScope.settle() {
        runCurrent()
        uptime += ALERT_HOLD_MS
    }

    private suspend fun TestScope.nowLists(
        a: Alert,
        vararg orders: WebshopOrderSummary,
    ) {
        coEvery { a.engine.hubriseListWebshopOrders() } returns orders.toList()
        a.r.store.fetchOrders()
        settle()
    }

    @Test
    fun theOrderThatWaitsLongestShowsAndTheOthersAreCounted() =
        runTest {
            val a =
                alert(
                    webshopOrder(1, createdAt = "2026-10-09T10:28:00Z"),
                    webshopOrder(2, createdAt = "2026-10-09T10:26:00Z"),
                    webshopOrder(3, hubrise = "accepted", fiscal = "signed_n"),
                )

            assertEquals(2L, a.shown)
            assertEquals(1, a.state.more)
        }

    @Test
    fun withoutAnOperatorOrInTrainingNothingShows() =
        runTest {
            assertNull(alert(webshopOrder(1), user = null).shown)

            training.value = true
            val a = alert(webshopOrder(1))
            a.model.open()
            runCurrent()
            assertNull(a.shown)
        }

    @Test
    fun duringAPaymentItOpensOnlyWhenAskedForAndClosesAfterTheAnswer() =
        runTest {
            val a = alert(webshopOrder(1), webshopOrder(2), popsUp = false)
            coEvery { a.engine.webshopAcceptOrder(any()) } coAnswers {
                coEvery { a.engine.hubriseListWebshopOrders() } returns listOf(webshopOrder(2))
                accepted()
            }
            assertNull(a.shown)

            a.model.open()
            settle()
            assertEquals(1L, a.shown)
            a.model.accept()
            settle()

            assertNull(a.shown)
        }

    @Test
    fun plusTardPutsTheWaitingOrdersAsideAndTheNextNewOneOpensItAgain() =
        runTest {
            val a = alert(webshopOrder(1), webshopOrder(2))
            a.model.later()
            settle()
            assertNull(a.shown)

            nowLists(a, webshopOrder(1), webshopOrder(2), webshopOrder(3))
            assertEquals(3L, a.shown)
            assertEquals(0, a.state.more)

            a.model.open()
            settle()
            assertEquals(1L, a.shown)
            assertEquals(2, a.state.more)
        }

    @Test
    fun accepterSendsTheTimeOfTheButton() =
        runTest {
            val choices = AcceptChoices(AcceptFrom.NOW, listOf(15L, 30L), proposed = 15L)
            val a = alert(webshopOrder(1).copy(acceptChoices = choices))
            val request = slot<AcceptRequest>()
            coEvery { a.engine.webshopAcceptOrder(capture(request)) } returns accepted()

            a.model.pickMinutes(30L)
            runCurrent()
            assertEquals("13:00", WebshopRules.acceptClock(requireNotNull(a.state.order), a.state.now, a.state.minutes))
            a.model.accept()
            settle()

            assertEquals("2026-10-09T11:00:00Z", request.captured.confirmedTime)
        }

    @Test
    fun aTapMadeAsTheAlertComesUpIsIgnored() =
        runTest {
            val a = alert()
            coEvery { a.engine.webshopAcceptOrder(any()) } returns accepted()
            coEvery { a.engine.hubriseListWebshopOrders() } returns listOf(webshopOrder(1))
            a.r.store.fetchOrders()
            runCurrent()
            assertEquals(1L, a.shown)

            // The finger was on its way to the screen below.
            a.model.accept()
            a.model.later()
            a.model.askReject()
            runCurrent()
            assertEquals(1L, a.shown)
            assertFalse(a.state.refusing)
            coVerify(exactly = 0) { a.engine.webshopAcceptOrder(any()) }

            uptime += ALERT_HOLD_MS
            a.model.accept()
            settle()
            coVerify(exactly = 1) { a.engine.webshopAcceptOrder(any()) }
        }

    @Test
    fun aSecondTapDuringTheSignatureSendsNothing() =
        runTest {
            val a = alert(webshopOrder(1))
            val gate = CompletableDeferred<Unit>()
            coEvery { a.engine.webshopAcceptOrder(any()) } coAnswers {
                gate.await()
                accepted()
            }

            a.model.accept()
            settle()
            assertTrue(a.state.busy)
            a.model.accept()
            a.model.later()
            gate.complete(Unit)
            settle()

            assertFalse(a.state.busy)
            coVerify(exactly = 1) { a.engine.webshopAcceptOrder(any()) }
        }

    @Test
    fun refuserAsksForTheReasonThenSendsIt() =
        runTest {
            val a = alert(webshopOrder(1))
            coEvery { a.engine.webshopRejectOrder(any(), any()) } returns Unit

            a.model.askReject()
            settle()
            assertTrue(a.state.refusing)
            a.model.reject()
            settle()
            coVerify(exactly = 0) { a.engine.webshopRejectOrder(any(), any()) }

            a.model.pickReason(RejectReason.TOO_BUSY)
            a.model.reject()
            settle()

            coVerify(exactly = 1) { a.engine.webshopRejectOrder(1L, "too_busy") }
            assertFalse(a.state.refusing)
        }

    @Test
    fun retourFromTheReasonsShowsTheOrderAgain() =
        runTest {
            val a = alert(webshopOrder(1))
            a.model.askReject()
            settle()

            a.model.keepOrder()
            settle()

            assertFalse(a.state.refusing)
            assertEquals(1L, a.shown)
        }

    @Test
    fun aRefusedAcceptanceKeepsTheAlertOpen() =
        runTest {
            val a = alert(webshopOrder(1), popsUp = false)
            coEvery { a.engine.webshopAcceptOrder(any()) } throws PosException.Coded("fdm_unreachable", emptyMap())
            a.model.open()
            settle()

            a.model.accept()
            settle()

            assertEquals(1L, a.shown)
            assertFalse(a.state.busy)
        }

    @Test
    fun anApprenticeSeesTheOrderAndCannotAnswerIt() =
        runTest {
            val a = alert(webshopOrder(1), user = apprentice)

            assertEquals(1L, a.shown)
            assertFalse(a.state.canTakePayment)
            a.model.accept()
            a.model.askReject()
            settle()

            assertFalse(a.state.refusing)
            coVerify(exactly = 0) { a.engine.webshopAcceptOrder(any()) }
        }

    @Test
    fun anOrderToCheckIsNeverAcceptedFromTheAlert() =
        runTest {
            val review = webshopState(1, "pending", resolution = "review", attention = listOf(Attention.NoItems))
            val a = alert(webshopOrder(1, state = review))

            a.model.accept()
            settle()

            coVerify(exactly = 0) { a.engine.webshopAcceptOrder(any()) }
        }

    @Test
    fun theCountdownFollowsTheClock() =
        runTest {
            val a = alert(webshopOrder(1))
            a.r.clock.now = NOW.plusSeconds(5)

            a.model.tick()
            runCurrent()

            assertEquals(NOW.plusSeconds(5), a.state.now)
        }
}
