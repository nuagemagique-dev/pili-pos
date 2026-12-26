package dev.nuagemagique.pilipos.platform.kiosk

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class KioskExitViewModelTest {
    private var runs = 0
    private var result: KioskExitResult = KioskExitResult.Done

    private fun viewModel() =
        KioskExitViewModel(
            checkPin = { pin ->
                check(pin == PIN) { "pin_wrong" }
                KioskExit.Confirmed("Marie")
            },
            exit = { _, stop ->
                runs++
                stop()
                result
            },
        )

    @Before
    fun setUp() = Dispatchers.setMain(UnconfinedTestDispatcher())

    @After
    fun tearDown() = Dispatchers.resetMain()

    @Test
    fun nothingRunsWithoutTheConfirmation() =
        runTest {
            val vm = viewModel()
            vm.confirm()
            vm.submitPin(PIN) {}
            assertEquals(0, runs)
            vm.ask()
            assertEquals(KioskExitPhase.Confirming, vm.phase.value)
            vm.submitPin(PIN) {}
            assertEquals(0, runs)
            vm.cancel()
            assertEquals(KioskExitPhase.Idle, vm.phase.value)
            vm.confirm()
            assertEquals(KioskExitPhase.Idle, vm.phase.value)
        }

    @Test
    fun aWrongPinKeepsThePadOpenAndRunsNothing() =
        runTest {
            val vm = viewModel()
            vm.ask()
            vm.confirm()
            assertEquals(KioskExitPhase.AskingPin, vm.phase.value)
            assertTrue(runCatching { vm.submitPin("0000") {} }.isFailure)
            assertEquals(KioskExitPhase.AskingPin, vm.phase.value)
            assertEquals(0, runs)
            vm.cancel()
            vm.submitPin(PIN) {}
            assertEquals(KioskExitPhase.Idle, vm.phase.value)
            assertEquals(0, runs)
        }

    @Test
    fun aConfirmedExitRunsOnceAndStopsLockTask() =
        runTest {
            val vm = viewModel()
            var stopped = 0
            vm.ask()
            vm.confirm()
            vm.submitPin(PIN) { stopped++ }
            vm.submitPin(PIN) { stopped++ }
            assertEquals(1, runs)
            assertEquals(1, stopped)
            assertEquals(KioskExitPhase.Finished(KioskExitResult.Done), vm.phase.value)
            vm.ask()
            assertEquals(KioskExitPhase.Finished(KioskExitResult.Done), vm.phase.value)
        }

    @Test
    fun aFailedExitCanBeAskedAgain() =
        runTest {
            result = KioskExitResult.Failed("x")
            val vm = viewModel()
            vm.ask()
            vm.confirm()
            vm.submitPin(PIN) {}
            vm.ask()
            assertEquals(KioskExitPhase.Confirming, vm.phase.value)
        }

    private companion object {
        const val PIN = "4321"
    }
}
