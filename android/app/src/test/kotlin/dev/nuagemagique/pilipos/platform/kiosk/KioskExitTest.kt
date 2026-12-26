package dev.nuagemagique.pilipos.platform.kiosk

import dev.nuagemagique.pilipos.platform.audit.PlatformAudit
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runTest
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import uniffi.pos_ffi.PosException

@RunWith(RobolectricTestRunner::class)
class KioskExitTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val calls = mutableListOf<String>()
    private var refusal: Exception? = null
    private var owner = true
    private var clearFails = false

    private val audit by lazy { PlatformAudit(tmp.root, { 0L }, UnconfinedTestDispatcher(), { 10002L to "1.0.2" }, { 1 }) }

    private fun exit() =
        KioskExit(
            confirmManager = { pin ->
                calls += "pin $pin"
                refusal?.let { throw it }
                "Marie"
            },
            isOwner = { owner },
            revertPolicies = {
                calls += "revert"
                listOf("show:x")
            },
            releaseKiosk = { calls += "release" },
            clearOwner = {
                calls += "clear"
                if (clearFails) throw SecurityException("refused") else owner = false
            },
            audit = audit,
            endSupport = { calls += "support" },
        )

    private suspend fun KioskExit.confirmedExit(stopLockTask: () -> Unit) = exit(confirm(PIN), stopLockTask)

    private suspend fun KioskExit.refused(): Throwable? = runCatching { confirm(PIN) }.exceptionOrNull()

    private fun events(): List<String> = audit.files().first().readLines().map { JSONObject(it).getString("event") }

    @Test
    fun aManagerLeavesTheKioskInOrderAndTheRunIsAudited() =
        runTest {
            val result = exit().confirmedExit { calls += "stopLockTask" }
            assertEquals(KioskExitResult.Done, result)
            assertEquals(listOf("pin $PIN", "support", "revert", "stopLockTask", "release", "clear"), calls)
            assertEquals(listOf("exit_started", "exited"), events())
            val started = JSONObject(audit.files().first().readLines().first())
            assertEquals("Marie", started.getJSONObject("detail").getString("by"))
            val last = JSONObject(audit.files().first().readLines().last())
            assertEquals("kiosk", last.getString("kind"))
            assertEquals("show:x", last.getJSONObject("detail").getString("policy_failed"))
        }

    @Test
    fun anExitThatStartedRunsToItsEndWhenTheScreenCloses() =
        runTest {
            val screen =
                launch(UnconfinedTestDispatcher(testScheduler)) {
                    exit().confirmedExit {
                        calls += "stopLockTask"
                        coroutineContext.cancel()
                    }
                }
            screen.join()
            assertEquals(listOf("pin $PIN", "support", "revert", "stopLockTask", "release", "clear"), calls)
            assertEquals(listOf("exit_started", "exited"), events())
        }

    @Test
    fun aNonManagerChangesNothing() =
        runTest {
            refusal = PosException.Coded("forbidden", emptyMap())
            assertEquals(refusal, exit().refused())
            assertEquals(listOf("pin $PIN"), calls)
            assertEquals(listOf("exit_refused"), events())
        }

    @Test
    fun aWrongPinChangesNothingAndIsAudited() =
        runTest {
            refusal = PosException.Coded("pin_wrong", emptyMap())
            assertEquals(refusal, exit().refused())
            assertEquals(listOf("pin $PIN"), calls)
            val row = JSONObject(audit.files().first().readLines().single())
            assertEquals("pin_wrong", row.getJSONObject("detail").getString("code"))
        }

    @Test
    fun anEngineThatDoesNotAnswerIsNotAManager() =
        runTest {
            refusal = IllegalStateException("engine down")
            assertEquals(refusal, exit().refused())
            assertEquals(listOf("pin $PIN"), calls)
            assertEquals(listOf("exit_refused"), events())
        }

    @Test
    fun aRefusedClearIsReportedAfterTheKioskIsReleased() =
        runTest {
            clearFails = true
            val result = exit().confirmedExit { error("not in lock task") }
            assertTrue(result is KioskExitResult.Failed)
            assertTrue((result as KioskExitResult.Failed).detail.contains("SecurityException"))
            assertEquals(listOf("pin $PIN", "support", "revert", "release", "clear"), calls)
            assertEquals(listOf("exit_started", "exit_failed"), events())
        }

    @Test
    fun withoutTheOwnerRoleTheKioskIsStillReleasedAndNothingIsCleared() =
        runTest {
            owner = false
            assertEquals(KioskExitResult.Done, exit().confirmedExit { calls += "stopLockTask" })
            assertEquals(listOf("pin $PIN", "support", "revert", "stopLockTask", "release"), calls)
        }

    private companion object {
        const val PIN = "4321"
    }
}
