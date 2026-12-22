package dev.nuagemagique.pilipos.ui.scaffold

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.engine.EngineFixture
import dev.nuagemagique.pilipos.feature.tables.TablesRoutes
import dev.nuagemagique.pilipos.ui.feedback.ToastVariant
import io.mockk.coEvery
import io.mockk.coVerify
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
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
import uniffi.pos_ffi.OpenShift
import uniffi.pos_ffi.PosException
import uniffi.pos_ffi.SocialResult
import uniffi.pos_ffi.StaffSwitch
import uniffi.pos_ffi.User
import uniffi.pos_ffi.UserRole

private const val WAITER_INSZ = "95030300345"
private const val LATE_INSZ = "96040400456"
private const val COOK_INSZ = "88010112345"

/** The user menu while one tap switches staff: the names, the hand-over, the end of shift and the own PIN. */
@OptIn(ExperimentalCoroutinesApi::class)
@Suppress("TooManyFunctions")
@RunWith(RobolectricTestRunner::class)
class HeaderStaffSwitchTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()

    private val waiter = User(insz = WAITER_INSZ, name = "Chen", role = UserRole.WAITER, active = true, hasPin = false)
    private val late = User(insz = LATE_INSZ, name = "Dominique", role = UserRole.CASHIER, active = true, hasPin = true)
    private val cook = User(COOK_INSZ, "Dao", UserRole.WAITER, active = true, hasPin = false, presenceOnly = true)

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    /** Everyone is on shift; Alice and Bob identified themselves, Dominique did not, Chen has no PIN, Dao never sells. */
    private suspend fun TestScope.start(
        area: HeaderArea = HeaderArea.ORDER,
        enabled: Boolean = true,
        who: User = admin,
    ): ScaffoldRig {
        val f: EngineFixture = scaffoldFixture(tmp.root)
        val crew = listOf(admin, cashier, waiter, late, cook)
        coEvery { f.engine.listUsers() } returns crew
        coEvery { f.engine.listOpenShifts() } returns crew.map { OpenShift(it.insz, "2026-10-09 09:05:00") }
        coEvery { f.engine.getStaffSwitch() } returns
            StaffSwitch(enabled, if (enabled) listOf(ADMIN_INSZ, CASHIER_INSZ) else emptyList())
        val r = startScaffold(f, context, area)
        r.login(who)
        runCurrent()
        return r
    }

    private fun refused(code: String) = PosException.Coded(code, emptyMap())

    // ── The names ─────────────────────────────────────────────────

    @Test
    fun theMenuListsTheOthersOnShiftWhoseNameIsEnough() =
        runTest {
            val r = start()

            r.model.openUserMenu()
            runCurrent()

            assertTrue(r.state.staffSwitch)
            assertEquals(listOf(StaffName(CASHIER_INSZ, "Bob"), StaffName(WAITER_INSZ, "Chen")), r.state.switchTo)
        }

    @Test
    fun someoneWhoLeftIsNotListed() =
        runTest {
            val r = start()
            coEvery { r.f.engine.listOpenShifts() } returns listOf(OpenShift(ADMIN_INSZ, "2026-10-09 09:05:00"))

            r.model.openUserMenu()
            runCurrent()

            assertEquals(emptyList<StaffName>(), r.state.switchTo)
        }

    @Test
    fun atTheCheckoutNobodyIsListed() =
        runTest {
            val r = start(HeaderArea.CHECKOUT)

            r.model.openUserMenu()
            runCurrent()

            assertTrue(r.state.staffSwitch)
            assertEquals(emptyList<StaffName>(), r.state.switchTo)
        }

    @Test
    fun withTheOptionOffTheMenuHasNoNamesAndTheStaffIsNotEvenRead() =
        runTest {
            val r = start(enabled = false)

            r.model.openUserMenu()
            runCurrent()

            assertTrue(r.state.userMenuOpen)
            assertFalse(r.state.staffSwitch)
            assertEquals(emptyList<StaffName>(), r.state.switchTo)
            coVerify(exactly = 0) { r.f.engine.listUsers() }
        }

    // ── The hand-over ─────────────────────────────────────────────

    @Test
    fun aTapOnANameHandsTheSessionOverClearsTheOrderAndOpensTables() =
        runTest {
            val r = start()
            r.openOrder(order(7, table = 3))
            coEvery { r.f.engine.switchUser(CASHIER_INSZ) } returns cashier
            r.model.openUserMenu()

            r.model.switchTo(CASHIER_INSZ)
            runCurrent()

            coVerify(exactly = 1) { r.f.engine.switchUser(CASHIER_INSZ) }
            assertEquals("Bob", r.state.userName)
            assertFalse(r.state.isManager)
            assertFalse(r.state.userMenuOpen)
            assertNull(r.order.current.value)
            assertEquals(listOf<HeaderEffect>(HeaderEffect.Navigate(TablesRoutes.TABLES)), r.effects)
        }

    @Test
    fun onTablesTheHandOverStaysThere() =
        runTest {
            val r = start(HeaderArea.TABLES)
            coEvery { r.f.engine.switchUser(CASHIER_INSZ) } returns cashier

            r.model.switchTo(CASHIER_INSZ)
            runCurrent()

            assertEquals("Bob", r.state.userName)
            assertEquals(emptyList<HeaderEffect>(), r.effects)
        }

    @Test
    fun aRefusedHandOverIsShownAndKeepsTheSessionAndTheOrder() =
        runTest {
            val r = start()
            r.openOrder(order(7, table = 3))
            coEvery { r.f.engine.switchUser(CASHIER_INSZ) } throws refused("staff_switch_payment")

            r.model.switchTo(CASHIER_INSZ)
            runCurrent()

            assertEquals(ToastVariant.Error, r.lastToast().variant)
            assertEquals(r.text("err_staff_switch_payment"), r.lastToast().message)
            assertEquals("Alice", r.state.userName)
            assertEquals(7L, r.order.current.value?.id)
            assertEquals(emptyList<HeaderEffect>(), r.effects)
        }

    @Test
    fun aSecondTapWhileTheHandOverRunsDoesNothing() =
        runTest {
            val r = start()
            val answer = CompletableDeferred<User>()
            coEvery { r.f.engine.switchUser(any()) } coAnswers { answer.await() }

            r.model.switchTo(CASHIER_INSZ)
            r.model.switchTo(WAITER_INSZ)
            answer.complete(cashier)
            runCurrent()

            coVerify(exactly = 1) { r.f.engine.switchUser(any()) }
            assertEquals("Bob", r.state.userName)
        }

    // ── The end of the shift ──────────────────────────────────────

    @Test
    fun theEndOfShiftAsksForThePinAndSignsNothingYet() =
        runTest {
            val r = start()
            r.model.openUserMenu()

            r.model.tapEndShift()
            runCurrent()

            assertTrue(r.state.endShiftPinOpen)
            assertFalse(r.state.endShiftArmed)
            assertFalse(r.state.userMenuOpen)
            coVerify(exactly = 0) { r.f.engine.workOut(any()) }
            coVerify(exactly = 0) { r.f.engine.endShift(any(), any()) }

            r.model.closeEndShiftPin()
            assertFalse(r.state.endShiftPinOpen)
            assertEquals("Alice", r.state.userName)
        }

    @Test
    fun thePinEndsTheShiftAndOpensTheLoginScreen() =
        runTest {
            val r = start()
            r.openOrder(order(7, table = 3))
            coEvery { r.f.engine.endShift(ADMIN_INSZ, "1234") } returns SocialResult(true, null)
            r.model.tapEndShift()

            r.model.submitEndShiftPin("1234")
            runCurrent()

            coVerify(exactly = 1) { r.f.engine.endShift(ADMIN_INSZ, "1234") }
            assertFalse(r.state.endShiftPinOpen)
            assertNull(r.session.currentUser.value)
            assertNull(r.order.current.value)
            assertEquals(r.text("shift_ended", mapOf("name" to "Alice")), r.lastToast().message)
            assertEquals(listOf<HeaderEffect>(HeaderEffect.ToLogin), r.effects)
        }

    @Test
    fun aWrongPinIsThrownToThePadAndTheShiftGoesOn() =
        runTest {
            val r = start()
            coEvery { r.f.engine.endShift(ADMIN_INSZ, "0000") } throws refused("pin_wrong")
            r.model.tapEndShift()

            val failure = runCatching { r.model.submitEndShiftPin("0000") }.exceptionOrNull()
            runCurrent()

            assertEquals("pin_wrong", (failure as PosException.Coded).code)
            assertTrue(r.state.endShiftPinOpen)
            assertEquals("Alice", r.state.userName)
            assertEquals(emptyList<HeaderEffect>(), r.effects)
        }

    @Test
    fun aClockOutTheFdmDidNotTakeIsShownAndTheLoginScreenStillOpens() =
        runTest {
            val r = start()
            coEvery { r.f.engine.endShift(ADMIN_INSZ, "1234") } returns SocialResult(false, "FDM_ANSWER_PENDING")
            r.model.tapEndShift()

            r.model.submitEndShiftPin("1234")
            runCurrent()

            assertEquals(ToastVariant.Error, r.lastToast().variant)
            assertEquals(listOf<HeaderEffect>(HeaderEffect.ToLogin), r.effects)
        }

    @Test
    fun closingTheDialogWhileTheFdmAnswersDoesNotLoseTheEndOfTheShift() =
        runTest {
            val r = start()
            val answer = CompletableDeferred<SocialResult>()
            coEvery { r.f.engine.endShift(ADMIN_INSZ, "1234") } coAnswers { answer.await() }
            r.model.tapEndShift()
            val dialog = launch { r.model.submitEndShiftPin("1234") }
            runCurrent()

            dialog.cancel()
            r.model.closeEndShiftPin()
            answer.complete(SocialResult(true, null))
            runCurrent()

            assertNull(r.session.currentUser.value)
            assertEquals(listOf<HeaderEffect>(HeaderEffect.ToLogin), r.effects)
        }

    @Test
    fun someoneWithoutAPinStillEndsTheirShiftWithTwoTaps() =
        runTest {
            val r = start(who = waiter)
            coEvery { r.f.engine.workOut(WAITER_INSZ) } returns SocialResult(true, null)

            r.model.tapEndShift()
            assertTrue(r.state.endShiftArmed)
            assertFalse(r.state.endShiftPinOpen)
            r.model.tapEndShift()
            runCurrent()

            coVerify(exactly = 1) { r.f.engine.workOut(WAITER_INSZ) }
        }

    @Test
    fun withTheOptionOffTheEndOfShiftIsTwoTapsWithoutAPin() =
        runTest {
            val r = start(enabled = false)
            coEvery { r.f.engine.workOut(ADMIN_INSZ) } returns SocialResult(true, null)

            r.model.tapEndShift()
            assertTrue(r.state.endShiftArmed)
            r.model.tapEndShift()
            runCurrent()

            assertFalse(r.state.endShiftPinOpen)
            coVerify(exactly = 1) { r.f.engine.workOut(ADMIN_INSZ) }
            coVerify(exactly = 0) { r.f.engine.endShift(any(), any()) }
        }

    // ── The own PIN ───────────────────────────────────────────────

    @Test
    fun theNewPinIsKeptThenTheCurrentOneConfirmsIt() =
        runTest {
            val r = start()
            coEvery { r.f.engine.setPin(ADMIN_INSZ, "4321", "1234") } returns Unit
            r.model.openPin()
            runCurrent()
            assertTrue(r.state.pinNeedsCurrent)
            assertFalse(r.state.pinConfirming)

            r.model.submitPin("4321")
            runCurrent()
            assertTrue(r.state.pinConfirming)
            assertTrue(r.state.pinOpen)
            coVerify(exactly = 0) { r.f.engine.setPin(any(), any(), any()) }

            r.model.submitCurrentPin("1234")
            runCurrent()
            coVerify(exactly = 1) { r.f.engine.setPin(ADMIN_INSZ, "4321", "1234") }
            assertEquals(r.text("pin_changed"), r.lastToast().message)

            r.model.closePin()
            assertFalse(r.state.pinOpen)
            assertFalse(r.state.pinConfirming)
        }

    @Test
    fun aWrongCurrentPinIsThrownToThePadAndTheNewOneIsKept() =
        runTest {
            val r = start()
            coEvery { r.f.engine.setPin(ADMIN_INSZ, "4321", "0000") } throws refused("pin_wrong")
            r.model.openPin()
            r.model.submitPin("4321")

            val failure = runCatching { r.model.submitCurrentPin("0000") }.exceptionOrNull()

            assertNotNull(failure)
            assertTrue(r.state.pinConfirming)
        }

    @Test
    fun aFirstPinHasNoCurrentOneToConfirmAndClosesTheDialog() =
        runTest {
            val r = start(who = waiter)
            coEvery { r.f.engine.setPin(WAITER_INSZ, "4321", null) } returns Unit
            r.model.openPin()

            r.model.submitPin("4321")
            runCurrent()

            coVerify(exactly = 1) { r.f.engine.setPin(WAITER_INSZ, "4321", null) }
            assertFalse(r.state.pinConfirming)
            assertFalse(r.state.pinOpen)
            assertEquals(r.text("pin_changed"), r.lastToast().message)

            // The end of the shift asks for that PIN at once.
            r.model.tapEndShift()
            assertTrue(r.state.endShiftPinOpen)
        }

    @Test
    fun aPinSetSinceTheLoginIsAskedAfterAll() =
        runTest {
            val r = start(who = waiter)
            coEvery { r.f.engine.setPin(WAITER_INSZ, "4321", null) } throws refused("pin_required")
            r.model.openPin()

            r.model.submitPin("4321")
            runCurrent()

            assertTrue(r.state.pinConfirming)
            assertTrue(r.state.pinOpen)
        }

    @Test
    fun aRefusedFirstPinIsThrownToThePad() =
        runTest {
            val r = start(who = waiter)
            coEvery { r.f.engine.setPin(WAITER_INSZ, "4321", null) } throws refused("pin_weak")
            r.model.openPin()

            val failure = runCatching { r.model.submitPin("4321") }.exceptionOrNull()

            assertEquals("pin_weak", (failure as PosException.Coded).code)
            assertTrue(r.state.pinOpen)
            assertFalse(r.state.pinConfirming)
        }
}
