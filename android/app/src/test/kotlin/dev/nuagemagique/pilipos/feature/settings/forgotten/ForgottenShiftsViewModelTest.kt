package dev.nuagemagique.pilipos.feature.settings.forgotten

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.feature.settings.SettingsEnv
import dev.nuagemagique.pilipos.feature.settings.admin
import dev.nuagemagique.pilipos.feature.settings.openEngine
import dev.nuagemagique.pilipos.feature.settings.settingsEnv
import dev.nuagemagique.pilipos.feature.settings.settingsFixture
import dev.nuagemagique.pilipos.ui.scaffold.forgottenShift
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
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import uniffi.pos_ffi.ForgottenShift
import uniffi.pos_ffi.PosException

/** The model of the panel "Départs oubliés": the list, and the hour a manager gives. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class ForgottenShiftsViewModelTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()
    private val open = forgottenShift()

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private class Rig(
        val env: SettingsEnv,
        val model: ForgottenShiftsViewModel,
    ) {
        val state get() = model.state.value
        val engine get() = env.f.engine
    }

    private suspend fun TestScope.start(login: Boolean = true): Rig {
        val f = settingsFixture(tmp.root)
        coEvery { f.engine.listForgottenShifts() } returns listOf(open)
        val env = settingsEnv(f, context)
        openEngine(env)
        if (login) with(env) { loginAs(admin) }
        val model = ForgottenShiftsViewModel(env.entry)
        model.refresh()
        runCurrent()
        return Rig(env, model)
    }

    @Test
    fun aManagerSeesTheList() =
        runTest {
            assertEquals(ForgottenShiftsUiState(shifts = listOf(open)), start().state)
        }

    @Test
    fun withoutAManagerNothingIsRead() =
        runTest {
            val r = start(login = false)

            assertNull(r.state.shifts)
            coVerify(exactly = 0) { r.engine.listForgottenShifts() }
        }

    @Test
    fun aFailedReadKeepsTheListAndSaysWhy() =
        runTest {
            val r = start()
            coEvery { r.engine.listForgottenShifts() } throws PosException.Coded("internal", emptyMap())

            r.model.refresh()
            runCurrent()

            assertEquals(listOf(open), r.state.shifts)
            assertNotNull(r.state.error)
        }

    @Test
    fun theHourGivenIsStoredOnceAndTheListIsTheAnswer() =
        runTest {
            val r = start()
            val answer = CompletableDeferred<List<ForgottenShift>>()
            coEvery { r.engine.setShiftLeftAt(open.shiftId, "22:30") } coAnswers { answer.await() }

            r.model.edit(open)
            r.model.confirm("22:30")
            r.model.confirm("22:30")
            r.model.cancel()
            runCurrent()
            assertEquals(ShiftHourEdit(open, busy = true), r.state.edit)

            val completed = listOf(open.copy(leftAt = "2026-12-25T21:30:00Z"))
            answer.complete(completed)
            runCurrent()

            assertEquals(ForgottenShiftsUiState(shifts = completed), r.state)
            coVerify(exactly = 1) { r.engine.setShiftLeftAt(any(), any()) }
        }

    @Test
    fun aRefusedHourStaysOnThePadWhichCanBeClosed() =
        runTest {
            val r = start()
            val refused = PosException.Coded("shift_left_at_invalid", emptyMap())
            coEvery { r.engine.setShiftLeftAt(any(), any()) } throws refused

            r.model.edit(open)
            r.model.confirm("05:00")
            runCurrent()
            assertEquals(ShiftHourEdit(open, error = r.env.describe(refused)), r.state.edit)

            r.model.cancel()
            assertNull(r.state.edit)
            r.model.confirm("22:30")
            runCurrent()
            coVerify(exactly = 1) { r.engine.setShiftLeftAt(any(), any()) }
        }
}
