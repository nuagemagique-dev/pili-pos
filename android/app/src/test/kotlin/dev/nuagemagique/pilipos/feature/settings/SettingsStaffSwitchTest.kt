package dev.nuagemagique.pilipos.feature.settings

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.ui.feedback.ToastVariant
import dev.nuagemagique.pilipos.ui.input.unhurried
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
import uniffi.pos_ffi.PosException
import uniffi.pos_ffi.StaffSwitch

/** The training switch, the own PIN and the badge note of the settings while one tap switches staff. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class SettingsStaffSwitchTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private class Rig(
        val env: SettingsEnv,
        val model: SettingsViewModel,
    ) {
        val state get() = model.state.value
        val engine get() = env.f.engine
    }

    private suspend fun TestScope.start(enabled: Boolean = true): Rig {
        val f = settingsFixture(tmp.root)
        coEvery { f.engine.getStaffSwitch() } returns StaffSwitch(enabled, if (enabled) listOf(ADMIN_INSZ) else emptyList())
        val env = settingsEnv(f, context)
        openEngine(env)
        with(env) { loginAs(admin) }
        val model = SettingsViewModel(env.entry, unhurried())
        runCurrent()
        return Rig(env, model)
    }

    /** The training switch, then the confirm button of its question. */
    private fun TestScope.confirmTraining(r: Rig) {
        r.model.toggleTraining()
        runCurrent()
        assertTrue(r.state.trainingArmed)
        coVerify(exactly = 0) { r.engine.setTrainingMode(any(), any()) }
        r.model.toggleTraining()
        runCurrent()
    }

    @Test
    fun trainingTurnsOnAfterItsQuestionWithoutAPin() =
        runTest {
            val r = start()
            coEvery { r.engine.setTrainingMode(true, null) } returns true

            confirmTraining(r)

            coVerify(exactly = 1) { r.engine.setTrainingMode(true, null) }
            assertTrue(r.state.training)
            assertFalse(r.state.trainingPin)
        }

    @Test
    fun whenTheEngineStillWantsThePinTheTrainingPadOpens() =
        runTest {
            val r = start()
            coEvery { r.engine.setTrainingMode(true, null) } throws PosException.Coded("pin_required", emptyMap())

            confirmTraining(r)

            assertTrue(r.state.trainingPin)
            assertFalse(r.state.training)
        }

    @Test
    fun anyOtherRefusalOfTheTrainingIsAToast() =
        runTest {
            val r = start()
            val refusal = PosException.Coded("open_orders_training", emptyMap())
            coEvery { r.engine.setTrainingMode(true, null) } throws refusal

            confirmTraining(r)

            assertFalse(r.state.trainingPin)
            assertFalse(r.state.training)
            assertEquals(ToastVariant.Error, r.env.lastToast().variant)
            assertEquals(r.env.describe(refusal), r.env.lastToast().message)
        }

    @Test
    fun theOwnPinIsConfirmedWithTheCurrentOne() =
        runTest {
            val r = start()
            coEvery { r.engine.setPin(ADMIN_INSZ, "4321", "1234") } returns Unit
            r.model.openPin(admin)
            assertTrue(r.state.pin!!.confirmed)

            r.model.submitChosenPin("4321")
            assertEquals(PinStage.ConfirmWithManager, r.state.pin?.stage)
            coVerify(exactly = 0) { r.engine.setPin(any(), any(), any()) }

            r.model.confirmWithManagerPin("1234")
            coVerify(exactly = 1) { r.engine.setPin(ADMIN_INSZ, "4321", "1234") }
            assertEquals(r.env.text("pin_changed"), r.env.lastToast().message)
        }

    @Test
    fun withTheOptionOffOnlyAFirstOwnPinNeedsNoConfirmationAndTrainingAsksForThePin() =
        runTest {
            val r = start(enabled = false)
            r.model.openPin(admin)
            assertTrue(r.state.pin!!.confirmed)
            r.model.closePin()
            r.model.openPin(admin.copy(hasPin = false))
            assertFalse(r.state.pin!!.confirmed)
            r.model.closePin()

            confirmTraining(r)

            assertTrue(r.state.trainingPin)
            coVerify(exactly = 0) { r.engine.setTrainingMode(any(), any()) }
        }

    @Test
    fun theBadgePanelKnowsWhetherABadgeIsEnoughForAManager() =
        runTest {
            assertTrue(start(enabled = true).state.badge.managersByBadge)
        }

    @Test
    fun withTheOptionOffAManagerStillTypesThePinAfterTheBadge() =
        runTest {
            assertFalse(start(enabled = false).state.badge.managersByBadge)
        }
}
