package dev.nuagemagique.pilipos.feature.settings.staffswitch

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.feature.settings.ADMIN_INSZ
import dev.nuagemagique.pilipos.feature.settings.SettingsEnv
import dev.nuagemagique.pilipos.feature.settings.admin
import dev.nuagemagique.pilipos.feature.settings.openEngine
import dev.nuagemagique.pilipos.feature.settings.settingsEnv
import dev.nuagemagique.pilipos.feature.settings.settingsFixture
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
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import uniffi.pos_ffi.PosException
import uniffi.pos_ffi.StaffSwitch

/** The model of the panel "Changer de personne d'un appui": read, turn on and off, refusals. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class StaffSwitchViewModelTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()
    private val off = StaffSwitch(enabled = false, ready = emptyList())
    private val on = StaffSwitch(enabled = true, ready = listOf(ADMIN_INSZ))

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private class Rig(
        val env: SettingsEnv,
        val model: StaffSwitchViewModel,
    ) {
        val state get() = model.state.value
        val engine get() = env.f.engine
    }

    private suspend fun TestScope.start(stored: StaffSwitch = off): Rig {
        val f = settingsFixture(tmp.root)
        coEvery { f.engine.getStaffSwitch() } returns stored
        val env = settingsEnv(f, context)
        openEngine(env)
        with(env) { loginAs(admin) }
        val model = StaffSwitchViewModel(env.entry)
        runCurrent()
        return Rig(env, model)
    }

    @Test
    fun thePanelShowsTheStoredOption() =
        runTest {
            assertEquals(StaffSwitchUiState(enabled = true), start(stored = on).state)
        }

    @Test
    fun turningItOnReachesTheEngineAndTheScreensThatFollowIt() =
        runTest {
            val r = start()
            coEvery { r.engine.setStaffSwitch(true) } returns on

            r.model.setEnabled(true)
            runCurrent()

            coVerify(exactly = 1) { r.engine.setStaffSwitch(true) }
            assertTrue(r.state.enabled)
            assertFalse(r.state.busy)
            assertEquals(on, r.env.session.staffSwitch.value)
        }

    @Test
    fun aRefusalIsShownNothingChangesAndTheNextTryClearsIt() =
        runTest {
            val r = start()
            val refusal = PosException.Coded("forbidden", emptyMap())
            coEvery { r.engine.setStaffSwitch(true) } throws refusal

            r.model.setEnabled(true)
            runCurrent()
            assertEquals(r.env.describe(refusal), r.state.error)
            assertFalse(r.state.enabled)
            assertFalse(r.state.busy)

            coEvery { r.engine.setStaffSwitch(true) } returns on
            r.model.setEnabled(true)
            runCurrent()
            assertNull(r.state.error)
            assertTrue(r.state.enabled)
        }

    @Test
    fun aTapOnTheCurrentChoiceSendsNothing() =
        runTest {
            val r = start(stored = on)

            r.model.setEnabled(true)
            runCurrent()

            coVerify(exactly = 0) { r.engine.setStaffSwitch(any()) }
        }

    @Test
    fun aSecondTapWhileTheFirstIsSavedSendsNothingMore() =
        runTest {
            val r = start()
            val answer = CompletableDeferred<StaffSwitch>()
            coEvery { r.engine.setStaffSwitch(any()) } coAnswers { answer.await() }

            r.model.setEnabled(true)
            assertTrue(r.state.busy)
            r.model.setEnabled(true)
            answer.complete(on)
            runCurrent()

            coVerify(exactly = 1) { r.engine.setStaffSwitch(any()) }
            assertTrue(r.state.enabled)
        }
}
