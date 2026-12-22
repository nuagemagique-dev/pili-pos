package dev.nuagemagique.pilipos.platform.kiosk

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class KioskExitViewModelTest {
    private var runs = 0
    private var result: KioskExitResult = KioskExitResult.Done

    private fun viewModel() =
        KioskExitViewModel { stop ->
            runs++
            stop()
            result
        }

    @Before
    fun setUp() = Dispatchers.setMain(UnconfinedTestDispatcher())

    @After
    fun tearDown() = Dispatchers.resetMain()

    @Test
    fun nothingRunsWithoutTheConfirmation() {
        val vm = viewModel()
        vm.confirm {}
        assertEquals(0, runs)
        vm.ask()
        assertEquals(KioskExitPhase.Confirming, vm.phase.value)
        vm.cancel()
        assertEquals(KioskExitPhase.Idle, vm.phase.value)
        vm.confirm {}
        assertEquals(0, runs)
    }

    @Test
    fun aConfirmedExitRunsOnceAndStopsLockTask() {
        val vm = viewModel()
        var stopped = 0
        vm.ask()
        vm.confirm { stopped++ }
        vm.confirm { stopped++ }
        assertEquals(1, runs)
        assertEquals(1, stopped)
        assertEquals(KioskExitPhase.Finished(KioskExitResult.Done), vm.phase.value)
        vm.ask()
        assertEquals(KioskExitPhase.Finished(KioskExitResult.Done), vm.phase.value)
    }

    @Test
    fun aFailedExitCanBeAskedAgain() {
        result = KioskExitResult.Failed("x")
        val vm = viewModel()
        vm.ask()
        vm.confirm {}
        vm.ask()
        assertEquals(KioskExitPhase.Confirming, vm.phase.value)
    }
}
