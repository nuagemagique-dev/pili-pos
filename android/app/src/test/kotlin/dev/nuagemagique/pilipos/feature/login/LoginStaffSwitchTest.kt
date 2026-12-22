package dev.nuagemagique.pilipos.feature.login

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.engine.EngineFixture
import dev.nuagemagique.pilipos.ui.feedback.ToastVariant
import io.mockk.coEvery
import io.mockk.coVerify
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import uniffi.pos_ffi.PosException
import uniffi.pos_ffi.SocialResult
import uniffi.pos_ffi.StaffSwitch

/** The login screen while one tap switches staff: who logs in by their name, who types the PIN, and the end of a shift. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class LoginStaffSwitchTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    /** Alice (manager) and Bob on shift; [ready] are the people whose name is enough. */
    private suspend fun TestScope.start(
        ready: List<String> = listOf(ADMIN_INSZ, CASHIER_INSZ),
        enabled: Boolean = true,
        onShift: List<String> = listOf(ADMIN_INSZ, CASHIER_INSZ),
        arrange: (EngineFixture) -> Unit = {},
    ): LoginRig {
        val f = loginFixture(tmp.root)
        coEvery { f.engine.listOpenShifts() } returns onShift.map { shift(it) }
        coEvery { f.engine.getStaffSwitch() } returns StaffSwitch(enabled, if (enabled) ready else emptyList())
        arrange(f)
        return startLogin(f, context)
    }

    private fun refused(code: String) = PosException.Coded(code, emptyMap())

    @Test
    fun oneTapOnTheNameOfAReadyPersonLogsThemInWithoutAPin() =
        runTest {
            val r = start { f -> coEvery { f.engine.login(CASHIER_INSZ, null) } returns cashier }

            r.model.onTile(cashier)
            runCurrent()

            coVerify(exactly = 1) { r.f.engine.login(CASHIER_INSZ, null) }
            assertNull(r.state.pin)
            assertEquals(cashier, r.session.currentUser.value)
            assertEquals(LoginEffect.GoToTables, r.model.effects.first())
        }

    @Test
    fun aReadyManagerLogsInWithOneTapToo() =
        runTest {
            val r = start { f -> coEvery { f.engine.login(ADMIN_INSZ, null) } returns admin }

            r.model.onTile(admin)
            runCurrent()

            assertEquals(admin, r.session.currentUser.value)
            assertNull(r.state.pin)
        }

    @Test
    fun whenTheEngineWantsThePinAfterAllThePadOpens() =
        runTest {
            val r = start { f -> coEvery { f.engine.login(CASHIER_INSZ, null) } throws refused("pin_required") }

            r.model.onTile(cashier)
            runCurrent()

            assertEquals(cashier, r.state.pin?.user)
            assertFalse(r.state.pin!!.endShift)
            assertNull(r.state.error)
            assertNull(r.session.currentUser.value)
        }

    @Test
    fun anyOtherRefusalIsShownAndNoPadOpens() =
        runTest {
            val r = start { f -> coEvery { f.engine.login(CASHIER_INSZ, null) } throws refused("user_not_found") }

            r.model.onTile(cashier)
            runCurrent()

            assertNotNull(r.state.error)
            assertNull(r.state.pin)
        }

    @Test
    fun someoneOnShiftWhoDidNotIdentifyThemselfTypesThePin() =
        runTest {
            val r = start(ready = listOf(ADMIN_INSZ))

            r.model.onTile(cashier)
            runCurrent()

            assertEquals(cashier, r.state.pin?.user)
            coVerify(exactly = 0) { r.f.engine.login(any(), any()) }
        }

    @Test
    fun someoneOffShiftTypesThePinToStartTheirShift() =
        runTest {
            val r = start(onShift = listOf(ADMIN_INSZ))

            r.model.onTile(cashier)
            runCurrent()

            assertEquals(cashier, r.state.pin?.user)
            coVerify(exactly = 0) { r.f.engine.login(any(), any()) }
        }

    @Test
    fun terminerUnServiceOpensThePadThatEndsTheShiftOfTheNameTapped() =
        runTest {
            val r = start { f -> coEvery { f.engine.endShift(CASHIER_INSZ, "1234") } returns SocialResult(true, null) }
            assertTrue(r.state.offersEndShift)

            r.model.toggleEndShiftPick()
            runCurrent()
            assertTrue(r.state.endShiftPick)
            r.model.onTile(cashier)
            runCurrent()
            assertTrue(r.state.pin!!.endShift)
            coVerify(exactly = 0) { r.f.engine.login(any(), any()) }

            r.type("1234")
            runCurrent()

            coVerify(exactly = 1) { r.f.engine.endShift(CASHIER_INSZ, "1234") }
            assertFalse(r.state.endShiftPick)
            assertNull(r.state.pin)
            assertEquals(ToastVariant.Success, r.lastToast().variant)
        }

    @Test
    fun aSecondTapOnTheButtonGoesBackToLoggingIn() =
        runTest {
            val r = start { f -> coEvery { f.engine.login(CASHIER_INSZ, null) } returns cashier }
            r.model.toggleEndShiftPick()

            r.model.toggleEndShiftPick()
            r.model.onTile(cashier)
            runCurrent()

            assertFalse(r.state.endShiftPick)
            assertEquals(cashier, r.session.currentUser.value)
        }

    @Test
    fun withTheOptionOffTheTileOpensThePadAndTheButtonIsNotOffered() =
        runTest {
            val r = start(enabled = false)

            assertFalse(r.state.offersEndShift)
            r.model.onTile(cashier)
            runCurrent()

            assertEquals(cashier, r.state.pin?.user)
            assertFalse(r.state.pin!!.endShift)
            coVerify(exactly = 0) { r.f.engine.login(any(), any()) }
        }
}
