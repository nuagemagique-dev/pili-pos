package dev.nuagemagique.pilipos.platform.support

import android.app.Application
import dev.nuagemagique.pilipos.engine.EngineFixture
import dev.nuagemagique.pilipos.platform.audit.PlatformAudit
import io.mockk.coEvery
import io.mockk.coVerify
import io.mockk.mockk
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.pos_ffi.PosException
import uniffi.pos_ffi.SupportRunning
import uniffi.pos_ffi.SupportStatus

/** A [SupportTool] that records its calls. */
internal class FakeSupportTool : SupportTool {
    val calls = mutableListOf<String>()
    var available = true
    var control = true
    var problem: SupportProblem? = null

    override fun isAvailable(): Boolean = available

    override fun open(): Boolean {
        calls += "open"
        problem?.let { throw SupportToolException(it) }
        return control
    }

    override fun show() {
        calls += "show"
    }

    override fun close() {
        calls += "close"
    }

    override fun retire() {
        calls += "retire"
    }
}

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class)
class RemoteSupportTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val tool = FakeSupportTool()
    private var engineRuns = true
    private lateinit var fixture: EngineFixture
    private lateinit var audit: PlatformAudit

    private suspend fun TestScope.support(): RemoteSupport {
        fixture = EngineFixture(this, tmp.root)
        coEvery { fixture.engine.startRemoteSupport(INSZ, PIN) } returns SupportStatus(true, true, "Marie", STARTED)
        coEvery { fixture.engine.stopRemoteSupport() } returns SupportStatus(true, false, null, null)
        coEvery { fixture.engine.remoteSupportRunning() } coAnswers { SupportRunning(engineRuns, STARTED) }
        fixture.holder.open()
        audit = PlatformAudit(tmp.newFolder(), { 0L }, fixture.dispatcher, { 10002L to "1.0.2" }, { 1 })
        return RemoteSupport(fixture.gateway(this), tool, audit, backgroundScope, fixture.dispatcher)
    }

    private fun events(): List<String> = audit.files().first().readLines().map { JSONObject(it).getString("event") }

    @Test
    fun aSessionOpensTheToolAndIsAudited() =
        runTest {
            val support = support()
            support.start(INSZ, PIN)
            assertEquals(SupportSession("Marie", STARTED, canControl = true), support.session.value)
            support.stop()
            assertNull(support.session.value)
            assertEquals(listOf("open", "close"), tool.calls)
            coVerify(exactly = 1) { fixture.engine.stopRemoteSupport() }
            assertEquals(listOf("started", "stopped"), events())
        }

    @Test
    fun leavingTheKioskEndsTheSessionAndPutsTheToolAway() =
        runTest {
            val support = support()
            support.start(INSZ, PIN)
            support.closeLeftover()
            assertEquals(listOf("open"), tool.calls)
            support.retire()
            assertNull(support.session.value)
            assertEquals(listOf("open", "close", "retire"), tool.calls)
        }

    @Test
    fun aRefusedPinOpensNothing() =
        runTest {
            val support = support()
            coEvery { fixture.engine.startRemoteSupport(INSZ, "0000") } throws mockk<PosException>(relaxed = true)
            assertNotNull(runCatching { support.start(INSZ, "0000") }.exceptionOrNull())
            assertNull(support.session.value)
            assertEquals(emptyList<String>(), tool.calls)
        }

    @Test
    fun aToolThatDoesNotOpenGivesTheSessionUp() =
        runTest {
            val support = support()
            tool.problem = SupportProblem.NOT_GENUINE
            val failure = runCatching { support.start(INSZ, PIN) }.exceptionOrNull()
            assertEquals(SupportProblem.NOT_GENUINE, (failure as SupportToolException).problem)
            assertNull(support.session.value)
            assertEquals(listOf("open", "close"), tool.calls)
            coVerify(exactly = 1) { fixture.engine.stopRemoteSupport() }
            assertEquals(listOf("start_failed"), events())
        }

    @Test
    fun theToolClosesWhenTheEngineEndsTheSession() =
        runTest {
            val support = support()
            support.start(INSZ, PIN)
            advanceTimeBy(RemoteSupport.POLL_MILLIS * 3)
            runCurrent()
            assertNotNull(support.session.value)
            engineRuns = false
            advanceTimeBy(RemoteSupport.POLL_MILLIS)
            runCurrent()
            assertNull(support.session.value)
            assertEquals(listOf("open", "close"), tool.calls)
        }

    @Test
    fun theToolClosesWhenTheEngineNoLongerAnswers() =
        runTest {
            val support = support()
            support.start(INSZ, PIN)
            coEvery { fixture.engine.remoteSupportRunning() } throws IllegalStateException("gone")
            coEvery { fixture.engine.stopRemoteSupport() } throws IllegalStateException("gone")
            advanceTimeBy(RemoteSupport.POLL_MILLIS)
            runCurrent()
            assertNull(support.session.value)
            assertEquals("close", tool.calls.last())
        }

    @Test
    fun theToolIsClosedWhenTheAppStarts() =
        runTest {
            val support = support()
            support.onApplicationCreated(Application())
            runCurrent()
            assertEquals(listOf("close"), tool.calls)
        }

    @Test
    fun stopAndShowDoNothingWithoutASession() =
        runTest {
            val support = support()
            support.stop()
            support.show()
            assertEquals(emptyList<String>(), tool.calls)
        }

    private companion object {
        const val INSZ = "94060242576"
        const val PIN = "1234"
        const val STARTED = "2026-12-24T18:00:00Z"
    }
}
