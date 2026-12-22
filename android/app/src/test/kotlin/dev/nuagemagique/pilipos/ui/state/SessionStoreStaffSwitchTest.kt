package dev.nuagemagique.pilipos.ui.state

import dev.nuagemagique.pilipos.engine.EngineFixture
import io.mockk.coEvery
import io.mockk.coVerify
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import uniffi.pos_ffi.PosException
import uniffi.pos_ffi.StaffSwitch
import uniffi.pos_ffi.UserRole

/** The option "one tap once clocked in" of the session store: read, set, and the hand-over of the session. */
class SessionStoreStaffSwitchTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val on = StaffSwitch(enabled = true, ready = listOf("2"))

    private class Setup(
        val f: EngineFixture,
        val store: SessionStore,
    )

    private suspend fun TestScope.setup(arrange: (EngineFixture) -> Unit = {}): Setup {
        val f = EngineFixture(this, tmp.root)
        arrange(f)
        val store = SessionStore(f.gateway(this), f.events, backgroundScope)
        assertFalse("off until the engine answered", store.staffSwitch.value.enabled)
        f.holder.open()
        runCurrent()
        return Setup(f, store)
    }

    @Test
    fun theOptionIsReadWhenTheEngineTurnsReady() =
        runTest {
            val s = setup { f -> coEvery { f.engine.getStaffSwitch() } returns on }

            assertEquals(on, s.store.staffSwitch.value)
        }

    @Test
    fun aFailedFirstReadLeavesTheOptionOff() =
        runTest {
            val s = setup { f -> coEvery { f.engine.getStaffSwitch() } throws PosException.Internal("boom") }

            assertEquals(StaffSwitch(enabled = false, ready = emptyList()), s.store.staffSwitch.value)
        }

    @Test
    fun aLaterReadFollowsTheEngineAndAFailedOneKeepsTheLastValue() =
        runTest {
            val s = setup { f -> coEvery { f.engine.getStaffSwitch() } returns on }
            val both = on.copy(ready = listOf("2", "3"))
            coEvery { s.f.engine.getStaffSwitch() } returns both

            s.store.loadStaffSwitch()
            assertEquals(both, s.store.staffSwitch.value)

            coEvery { s.f.engine.getStaffSwitch() } throws PosException.Internal("boom")
            s.store.loadStaffSwitch()
            assertEquals(both, s.store.staffSwitch.value)
        }

    @Test
    fun settingTheOptionKeepsWhatTheEngineAnswered() =
        runTest {
            val s = setup()
            coEvery { s.f.engine.setStaffSwitch(true) } returns on

            s.store.setStaffSwitch(true)

            assertEquals(on, s.store.staffSwitch.value)
        }

    @Test
    fun aRefusedSettingPropagatesAndChangesNothing() =
        runTest {
            val s = setup { f -> coEvery { f.engine.getStaffSwitch() } returns on }
            coEvery { s.f.engine.setStaffSwitch(false) } throws PosException.Coded("forbidden", emptyMap())

            val failure = runCatching { s.store.setStaffSwitch(false) }.exceptionOrNull()

            assertEquals("forbidden", (failure as PosException.Coded).code)
            assertEquals(on, s.store.staffSwitch.value)
        }

    @Test
    fun switchingRemembersTheNextUserAndTheirRights() =
        runTest {
            val s = setup()
            val waiter = user(UserRole.WAITER, "2")
            coEvery { s.f.engine.login("1", null) } returns user(UserRole.ADMIN, "1")
            coEvery { s.f.engine.switchUser("2") } returns waiter
            s.store.login("1", null)

            assertSame(waiter, s.store.switchUser("2"))

            assertSame(waiter, s.store.currentUser.value)
            assertFalse(s.store.isManager.value)
            assertFalse(s.store.canTakePayment.value)
            coVerify(exactly = 0) { s.f.engine.logout() }
        }

    @Test
    fun aRefusedSwitchPropagatesAndKeepsTheSession() =
        runTest {
            val s = setup()
            val admin = user(UserRole.ADMIN, "1")
            coEvery { s.f.engine.login("1", null) } returns admin
            coEvery { s.f.engine.switchUser("2") } throws PosException.Coded("staff_switch_payment", emptyMap())
            s.store.login("1", null)

            val failure = runCatching { s.store.switchUser("2") }.exceptionOrNull()

            assertEquals("staff_switch_payment", (failure as PosException.Coded).code)
            assertSame(admin, s.store.currentUser.value)
            assertTrue(s.store.isManager.value)
        }

    @Test
    fun thePinIsRequiredByARefusedCallOrByARefusedSaleOnly() {
        assertTrue(KeptPin.isRequired(PosException.Coded("pin_required", emptyMap())))
        assertTrue(KeptPin.isRequired(OrderRefusedException("pin_required")))
        assertFalse(KeptPin.isRequired(PosException.Coded("pin_wrong", emptyMap())))
        assertFalse(KeptPin.isRequired(OrderRefusedException("fdm_unreachable")))
        assertFalse(KeptPin.isRequired(IllegalStateException("pin_required")))
    }
}
