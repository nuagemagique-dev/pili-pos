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

@RunWith(RobolectricTestRunner::class)
class KioskExitTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val calls = mutableListOf<String>()
    private var manager = true
    private var owner = true
    private var clearFails = false

    private val audit by lazy { PlatformAudit(tmp.root, { 0L }, UnconfinedTestDispatcher(), { 10002L to "1.0.2" }, { 1 }) }

    private fun exit() =
        KioskExit(
            isManager = { manager },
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

    private fun events(): List<String> = audit.files().first().readLines().map { JSONObject(it).getString("event") }

    @Test
    fun aManagerLeavesTheKioskInOrderAndTheRunIsAudited() =
        runTest {
            val result = exit().exit { calls += "stopLockTask" }
            assertEquals(KioskExitResult.Done, result)
            assertEquals(listOf("support", "revert", "stopLockTask", "release", "clear"), calls)
            assertEquals(listOf("exit_started", "exited"), events())
            val last = JSONObject(audit.files().first().readLines().last())
            assertEquals("kiosk", last.getString("kind"))
            assertEquals("show:x", last.getJSONObject("detail").getString("policy_failed"))
        }

    @Test
    fun anExitThatStartedRunsToItsEndWhenTheScreenCloses() =
        runTest {
            val screen =
                launch(UnconfinedTestDispatcher(testScheduler)) {
                    exit().exit {
                        calls += "stopLockTask"
                        coroutineContext.cancel()
                    }
                }
            screen.join()
            assertEquals(listOf("support", "revert", "stopLockTask", "release", "clear"), calls)
            assertEquals(listOf("exit_started", "exited"), events())
        }

    @Test
    fun aNonManagerChangesNothing() =
        runTest {
            manager = false
            assertEquals(KioskExitResult.NotManager, exit().exit { calls += "stopLockTask" })
            assertTrue(calls.isEmpty())
            assertEquals(listOf("exit_refused"), events())
        }

    @Test
    fun anEngineThatDoesNotAnswerIsNotAManager() =
        runTest {
            val exit =
                KioskExit({ error("engine down") }, { owner }, { emptyList() }, { calls += "release" }, { calls += "clear" }, audit)
            assertEquals(KioskExitResult.NotManager, exit.exit {})
            assertTrue(calls.isEmpty())
        }

    @Test
    fun aRefusedClearIsReportedAfterTheKioskIsReleased() =
        runTest {
            clearFails = true
            val result = exit().exit { error("not in lock task") }
            assertTrue(result is KioskExitResult.Failed)
            assertTrue((result as KioskExitResult.Failed).detail.contains("SecurityException"))
            assertEquals(listOf("support", "revert", "release", "clear"), calls)
            assertEquals(listOf("exit_started", "exit_failed"), events())
        }

    @Test
    fun withoutTheOwnerRoleTheKioskIsStillReleasedAndNothingIsCleared() =
        runTest {
            owner = false
            assertEquals(KioskExitResult.Done, exit().exit { calls += "stopLockTask" })
            assertEquals(listOf("support", "revert", "stopLockTask", "release"), calls)
        }
}
