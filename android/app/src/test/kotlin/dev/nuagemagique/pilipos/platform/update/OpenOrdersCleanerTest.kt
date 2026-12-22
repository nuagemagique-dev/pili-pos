package dev.nuagemagique.pilipos.platform.update

import dev.nuagemagique.pilipos.engine.EngineState
import dev.nuagemagique.pilipos.engine.EngineUnavailableException
import dev.nuagemagique.pilipos.platform.audit.PlatformAudit
import io.mockk.coEvery
import io.mockk.coJustRun
import io.mockk.coVerify
import io.mockk.coVerifyOrder
import io.mockk.every
import io.mockk.mockk
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Test
import uniffi.pos_ffi.CartLine
import uniffi.pos_ffi.LeaveReason
import uniffi.pos_ffi.PosEngineInterface
import uniffi.pos_ffi.PosException
import uniffi.pos_ffi.SlipOutcome
import uniffi.pos_ffi.UserRole

class OpenOrdersCleanerTest {
    private val engine: PosEngineInterface = readyEngine()
    private val audit = mockk<PlatformAudit>()
    private val cleaner = OpenOrdersCleaner(fakeGateway(engine), audit)

    @Before
    fun setUp() {
        coJustRun { audit.append(any(), any(), any()) }
        coEvery { engine.removeOrderLine(any()) } returns mockk()
        coEvery { engine.leaveOrder(any(), any()) } returns SlipOutcome.NOTHING_TO_PRINT
        coEvery { engine.listOpenOrders() } returns listOf(openOrder(1L))
        coEvery { engine.listOpenTakeaways() } returns listOf(openTakeaway(2L))
        coEvery { engine.listCartLines(1L) } returns listOf(line(10L), line(11L, bowl = 10L))
        coEvery { engine.listCartLines(2L) } returns listOf(line(20L))
    }

    private fun line(
        lineId: Long,
        bowl: Long? = null,
    ): CartLine =
        mockk {
            every { id } returns lineId
            every { bowlLineId } returns bowl
        }

    private fun audited(
        cleared: Int,
        failed: Int,
    ) = coVerify(exactly = 1) {
        audit.append("update", "orders_cleared", mapOf("cleared" to "$cleared", "failed" to "$failed"))
    }

    @Test
    fun everyItemIsRemovedThenTheOrderIsLeft() =
        runTest {
            assertEquals(ClearResult(cleared = 2, failed = 0), cleaner.clear())
            coVerifyOrder {
                engine.removeOrderLine(10L)
                engine.leaveOrder(1L, LeaveReason.NAVIGATE)
                engine.removeOrderLine(20L)
                engine.leaveOrder(2L, LeaveReason.NAVIGATE)
            }
            // The option goes with its bowl.
            coVerify(exactly = 0) { engine.removeOrderLine(11L) }
            audited(cleared = 2, failed = 0)
        }

    @Test
    fun anOrderTheEngineRefusesToEmptyIsLeftAndTheOthersAreStillCleared() =
        runTest {
            coEvery { engine.removeOrderLine(10L) } throws PosException.Coded("order_card_charged", emptyMap())
            assertEquals(ClearResult(cleared = 1, failed = 1), cleaner.clear())
            coVerify(exactly = 1) { engine.leaveOrder(1L, LeaveReason.NAVIGATE) }
            audited(cleared = 1, failed = 1)
        }

    @Test
    fun anOrderThatCannotBeLeftIsNotCleared() =
        runTest {
            coEvery { engine.leaveOrder(2L, any()) } throws PosException.Coded("fdm_unreachable", emptyMap())
            assertEquals(ClearResult(cleared = 1, failed = 1), cleaner.clear())
        }

    @Test
    fun someoneWhoIsNotAManagerClearsNothing() =
        runTest {
            coEvery { engine.getCurrentUser() } returns adminUser(UserRole.CASHIER)
            assertEquals(ClearResult(cleared = 0, failed = 0), cleaner.clear())
            coVerify(exactly = 0) { engine.removeOrderLine(any()) }
        }

    @Test
    fun anEngineThatIsNotReadyClearsNothingAndDoesNotThrow() =
        runTest {
            val gateway = mockk<dev.nuagemagique.pilipos.engine.EngineGateway>()
            coEvery { gateway.call<Any?>(any()) } throws EngineUnavailableException(EngineState.Opening)
            assertEquals(ClearResult(cleared = 0, failed = 0), OpenOrdersCleaner(gateway, audit).clear())
        }
}
