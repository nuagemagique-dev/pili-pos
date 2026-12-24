package dev.nuagemagique.pilipos.handheld

import dev.nuagemagique.pilipos.engine.EngineFixture
import dev.nuagemagique.pilipos.engine.HandheldAdminFactory
import io.mockk.coEvery
import io.mockk.coVerify
import io.mockk.justRun
import io.mockk.mockk
import io.mockk.verify
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import uniffi.pos_ffi.Disposable
import uniffi.pos_ffi.HandheldAdminInterface
import uniffi.pos_ffi.PosException

/** A mocked administration that can be destroyed, as the real one can. */
internal interface DisposableAdmin :
    HandheldAdminInterface,
    Disposable

@OptIn(ExperimentalCoroutinesApi::class)
class HandheldStartHookTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val admin = mockk<DisposableAdmin>()
    private var created = 0

    private fun TestScope.start(): Pair<EngineFixture, HandheldAdmins> {
        justRun { admin.destroy() }
        val fixture = EngineFixture(this, tmp.root)
        val gateway = fixture.gateway(this)
        val factory =
            HandheldAdminFactory {
                created += 1
                admin
            }
        val admins = HandheldAdmins(gateway, factory)
        HandheldStartHook(gateway, admins, backgroundScope).onApplicationCreated(mockk())
        runCurrent()
        return fixture to admins
    }

    @Test
    fun nothingRunsBeforeTheEngineIsOpen() =
        runTest {
            start()
            assertEquals(0, created)
        }

    @Test
    fun theServerStartsOnceTheEngineIsReadyAndIsLetGoWithIt() =
        runTest {
            coEvery { admin.startIfEnabled() } returns handheldStatus()
            coEvery { admin.status() } returns handheldStatus()
            val (fixture, admins) = start()
            fixture.holder.open()
            runCurrent()
            coVerify(exactly = 1) { admin.startIfEnabled() }
            // The page shares the object that holds the server.
            admins.call { it.status() }
            assertEquals(1, created)
            fixture.holder.close()
            runCurrent()
            verify(exactly = 1) { admin.destroy() }
        }

    @Test
    fun aServerWithoutANetworkIsTriedAgainUntilItListens() =
        runTest {
            coEvery { admin.startIfEnabled() } returnsMany listOf(handheldStatus(listening = null), handheldStatus())
            val (fixture, _) = start()
            fixture.holder.open()
            advanceTimeBy(HANDHELD_START_RETRY_MS * HANDHELD_START_TRIES)
            runCurrent()
            coVerify(exactly = 2) { admin.startIfEnabled() }
        }

    @Test
    fun aFailedStartIsTriedAFewTimesAndNeverTouchesTheEngine() =
        runTest {
            coEvery { admin.startIfEnabled() } throws PosException.Internal("port in use")
            val (fixture, _) = start()
            fixture.holder.open()
            advanceTimeBy(HANDHELD_START_RETRY_MS * (HANDHELD_START_TRIES + 2))
            runCurrent()
            coVerify(exactly = HANDHELD_START_TRIES) { admin.startIfEnabled() }
            assertEquals(true, fixture.gateway(this).ready.value)
        }
}
