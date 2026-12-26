package dev.nuagemagique.pilipos.ui.scaffold

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.ui.feedback.ToastVariant
import dev.nuagemagique.pilipos.ui.state.ForgottenShiftPrompt
import io.mockk.coEvery
import io.mockk.coVerify
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import uniffi.pos_ffi.ForgottenShift
import uniffi.pos_ffi.PosException
import uniffi.pos_ffi.SocialResult

/** The question about a forgotten end of shift, over the real session store: asked at each login, never in its way. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class ForgottenShiftStoreTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()

    private class Rig(
        val scaffold: ScaffoldRig,
    ) {
        val engine = scaffold.f.engine
        val store = scaffold.entry.forgottenShift()
        val now: ForgottenShiftPrompt? get() = store.prompt.value
        val toasts get() = scaffold.toasts.toasts.value
    }

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private suspend fun TestScope.start(shift: ForgottenShift? = forgottenShift()): Rig {
        val f = scaffoldFixture(tmp.root)
        val r = Rig(startScaffold(f, context, HeaderArea.TABLES))
        coEvery { f.engine.getForgottenShift() } returns shift
        return r
    }

    private suspend fun TestScope.login(r: Rig) {
        r.scaffold.login(cashier)
        runCurrent()
    }

    @Test
    fun aLoginAsksAboutTheForgottenShift() =
        runTest {
            val r = start()
            assertNull(r.now)

            login(r)

            assertEquals(ForgottenShiftPrompt(forgottenShift()), r.now)
        }

    @Test
    fun withoutOneNothingIsAsked() =
        runTest {
            val r = start(shift = null)

            login(r)

            assertNull(r.now)
            coVerify(exactly = 1) { r.engine.getForgottenShift() }
        }

    @Test
    fun aFailedReadNeverHoldsTheLoginBack() =
        runTest {
            val r = start()
            coEvery { r.engine.getForgottenShift() } throws PosException.Coded("internal", emptyMap())

            login(r)

            assertEquals(cashier, r.scaffold.session.currentUser.value)
            assertNull(r.now)
            assertTrue(r.toasts.isEmpty())
        }

    @Test
    fun oneTapToAnotherPersonAsksThatPerson() =
        runTest {
            val r = start()
            login(r)
            val hers = forgottenShift(id = 12L, name = "Alice")
            coEvery { r.engine.getForgottenShift() } returns hers
            coEvery { r.engine.switchUser(ADMIN_INSZ) } returns admin

            r.scaffold.session.switchUser(ADMIN_INSZ)
            runCurrent()

            assertEquals(hers, r.now?.shift)
        }

    @Test
    fun laterSignsNothingAndTheNextLoginAsksAgain() =
        runTest {
            val r = start()
            login(r)

            r.store.later()
            assertNull(r.now)
            coVerify(exactly = 0) { r.engine.closeForgottenShift(any()) }

            r.scaffold.session.lock()
            runCurrent()
            login(r)
            assertEquals(forgottenShift(), r.now?.shift)
        }

    @Test
    fun aLockTakesTheQuestionAway() =
        runTest {
            val r = start()
            login(r)

            r.scaffold.session.lock()
            runCurrent()

            assertNull(r.now)
        }

    @Test
    fun theHourIsSentOnceAndTheDepartureIsTold() =
        runTest {
            val r = start()
            login(r)
            val answer = CompletableDeferred<SocialResult>()
            coEvery { r.engine.closeForgottenShift("22:30") } coAnswers { answer.await() }

            r.store.close("22:30")
            r.store.close("22:30")
            runCurrent()
            assertEquals(true, r.now?.busy)
            // Signing: the question cannot be put off any more.
            r.store.later()
            assertEquals(true, r.now?.busy)

            answer.complete(SocialResult(success = true, error = null))
            runCurrent()

            assertNull(r.now)
            coVerify(exactly = 1) { r.engine.closeForgottenShift("22:30") }
            assertEquals(ToastVariant.Success, r.scaffold.lastToast().variant)
            assertEquals(r.scaffold.text("settings_presence_done_out", mapOf("name" to "Bob")), r.scaffold.lastToast().message)
        }

    @Test
    fun aRefusedHourAndAnFdmRefusalStayOnTheQuestionToTryAgain() =
        runTest {
            val r = start()
            login(r)
            coEvery { r.engine.closeForgottenShift("05:00") } throws PosException.Coded("shift_left_at_invalid", emptyMap())
            coEvery { r.engine.closeForgottenShift("22:30") } returns SocialResult(success = false, error = "FDM hors ligne")

            r.store.close("05:00")
            runCurrent()
            assertEquals(ForgottenShiftPrompt(forgottenShift(), error = r.scaffold.text("err_shift_left_at_invalid")), r.now)

            r.store.close("22:30")
            runCurrent()
            assertEquals(false, r.now?.busy)
            assertEquals(r.scaffold.entry.errors().textRaw("FDM hors ligne", AppLanguage.FR), r.now?.error)
            assertTrue(r.now?.error.orEmpty().contains("FDM"))
            assertTrue(r.toasts.isEmpty())

            coEvery { r.engine.closeForgottenShift("22:30") } returns SocialResult(success = true, error = null)
            r.store.close("22:30")
            runCurrent()
            assertNull(r.now)
        }

    @Test
    fun aLateAnswerNeverTouchesTheQuestionOfTheNextPerson() =
        runTest {
            val r = start()
            login(r)
            val answer = CompletableDeferred<SocialResult>()
            coEvery { r.engine.closeForgottenShift(any()) } coAnswers { answer.await() }
            r.store.close("22:30")
            runCurrent()

            val hers = forgottenShift(id = 12L, name = "Alice")
            coEvery { r.engine.getForgottenShift() } returns hers
            r.scaffold.login(admin)
            runCurrent()
            answer.complete(SocialResult(success = true, error = null))
            runCurrent()

            assertEquals(ForgottenShiftPrompt(hers), r.now)
        }

    @Test
    fun withoutAQuestionNothingIsSent() =
        runTest {
            val r = start(shift = null)
            login(r)

            r.store.close("22:30")
            runCurrent()

            coVerify(exactly = 0) { r.engine.closeForgottenShift(any()) }
        }
}
