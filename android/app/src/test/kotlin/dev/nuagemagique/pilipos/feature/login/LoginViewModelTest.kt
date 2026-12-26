package dev.nuagemagique.pilipos.feature.login

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.engine.EngineFixture
import dev.nuagemagique.pilipos.ui.scaffold.PRINTER_POLL_MS
import dev.nuagemagique.pilipos.ui.state.EventFeed
import io.mockk.coEvery
import io.mockk.coVerify
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import uniffi.pos_ffi.FdmSeverity
import uniffi.pos_ffi.LockReason
import uniffi.pos_ffi.PosEvent
import uniffi.pos_ffi.PosException
import uniffi.pos_ffi.SessionLocked
import uniffi.pos_ffi.UserRole

private const val SLOW_TERMINAL_MS = 45_000L

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class LoginViewModelTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private fun TestScope.fixture(): EngineFixture = loginFixture(tmp.root)

    private suspend fun TestScope.start(
        f: EngineFixture,
        open: Boolean = true,
    ): LoginRig = startLogin(f, context, open)

    // ── The line after an idle lock (UX audit L4) ─────────────────

    @Test
    fun anIdleLockOfTheEngineMakesTheScreenSayWhyUntilSomeoneLogsIn() =
        runTest {
            val f = fixture()
            val feed = EventFeed(f)
            val r = start(f)
            assertNull(r.state.idleLockedAfterMin)
            coEvery { f.engine.login(ADMIN_INSZ, "1234") } returns admin
            r.session.login(ADMIN_INSZ, "1234")

            feed.send(PosEvent.SessionLocked(SessionLocked(LockReason.IDLE, null, 300_000L)))
            runCurrent()
            assertEquals(5, r.state.idleLockedAfterMin)

            r.session.login(ADMIN_INSZ, "1234")
            runCurrent()
            assertNull(r.state.idleLockedAfterMin)
        }

    // ── Loading ───────────────────────────────────────────────────

    @Test
    fun loadsTheActiveUsersAndTheOpenShifts() =
        runTest {
            val f = fixture()
            val inactive = user("00000000000", "Gone", UserRole.WAITER, active = false)
            stubReads(f.engine, users = listOf(admin, inactive, cashier), shifts = listOf(shift(CASHIER_INSZ)))

            val r = start(f)

            assertEquals(listOf(admin, cashier), r.state.users)
            assertEquals("2026-10-09 09:05:00", r.state.shiftStart(CASHIER_INSZ))
            assertNull(r.state.shiftStart(ADMIN_INSZ))
            assertFalse(r.state.numpadMode)
        }

    @Test
    fun presenceOnlyStaffHaveNoTile() =
        runTest {
            val f = fixture()
            val cook = user("88010112345", "Dao", UserRole.WAITER, hasPin = false, presenceOnly = true)
            stubReads(f.engine, users = listOf(admin, cook, cashier))

            val r = start(f)

            assertEquals(listOf(admin, cashier), r.state.users)
            assertFalse(r.state.numpadMode)
        }

    @Test
    fun aListOfPresenceOnlyStaffAloneGivesTheNumpadMode() =
        runTest {
            val f = fixture()
            val cook = user("88010112345", "Dao", UserRole.WAITER, hasPin = false, presenceOnly = true)
            stubReads(f.engine, users = listOf(cook))

            val r = start(f)

            assertTrue(r.state.users.isEmpty())
            assertTrue(r.state.numpadMode)
        }

    @Test
    fun anEmptyUserListGivesTheNumpadMode() =
        runTest {
            val f = fixture()
            stubReads(f.engine, users = emptyList())

            val r = start(f)

            assertTrue(r.state.users.isEmpty())
            assertTrue(r.state.numpadMode)
        }

    @Test
    fun aFailingUserListGivesTheNumpadMode() =
        runTest {
            val f = fixture()
            coEvery { f.engine.listUsers() } throws PosException.Coded("boom", emptyMap())

            val r = start(f)

            assertTrue(r.state.numpadMode)
        }

    @Test
    fun aFailingShiftListGivesNoShift() =
        runTest {
            val f = fixture()
            coEvery { f.engine.listOpenShifts() } throws PosException.Coded("boom", emptyMap())

            val r = start(f)

            assertTrue(r.state.shifts.isEmpty())
            assertEquals(3, r.state.users.size)
        }

    @Test
    fun theFooterAndTheVersionNumberComeFromTheSettings() =
        runTest {
            val f = fixture()
            coEvery { f.engine.getSettings() } returns settings(training = true)

            val r = start(f)

            assertEquals("Chez Pili · POS1", r.state.footer)
            assertEquals("1.2.3", r.state.version)
            assertTrue(r.state.training)
        }

    @Test
    fun theEngineNotReadyGivesTheNumpadModeAndNoChecks() =
        runTest {
            val f = fixture()

            val r = start(f, open = false)

            assertTrue(r.state.numpadMode)
            assertTrue(r.state.users.isEmpty())
            assertEquals("", r.state.version)
            assertEquals("", r.state.footer)
            assertEquals(listOf(CheckId.Fdm), r.state.checks.map { it.id })
            assertTrue(r.state.checks.all { it.state == CheckState.None })
            assertTrue(r.state.checks.all { it.textKey == "check_not_configured" })
            // The numpad still works: nothing throws.
            r.typeInsz("1234")
            assertEquals("1234", r.state.insz)
        }

    // ── Start-up checks ───────────────────────────────────────────

    @Test
    fun theChecksReportEachDevice() =
        runTest {
            val f = fixture()
            coEvery { f.engine.checkKitchenPrinter() } returns false
            coEvery { f.engine.checkMailStatus() } returns mailStatus(configured = true, reachable = true)

            val r = start(f)

            val byId = r.state.checks.associateBy { it.id }
            assertEquals(StartupCheck(CheckId.Fdm, CheckState.Ok, "check_connected"), byId[CheckId.Fdm])
            assertEquals(StartupCheck(CheckId.Ticket, CheckState.Ok, "check_ready"), byId[CheckId.Ticket])
            assertEquals(StartupCheck(CheckId.Kitchen, CheckState.Err, "check_unreachable"), byId[CheckId.Kitchen])
            assertNull(byId[CheckId.Hubrise])
        }

    @Test
    fun theFdmSeverityGivesTheState() =
        runTest {
            listOf(
                FdmSeverity.BLOCKING to (CheckState.Err to "check_offline"),
                FdmSeverity.WARNING to (CheckState.Warn to "check_warning"),
                FdmSeverity.INFO to (CheckState.Ok to "check_connected"),
            ).forEach { (severity, expected) ->
                val f = fixture()
                coEvery { f.engine.fdmCheckNow() } returns fdmHealth(severity)
                val r = start(f)
                assertEquals(StartupCheck(CheckId.Fdm, expected.first, expected.second), r.state.checks.first())
            }
        }

    @Test
    fun anFdmThatDoesNotAnswerIsOffline() =
        runTest {
            val f = fixture()
            coEvery { f.engine.fdmCheckNow() } returns
                fdmHealth(FdmSeverity.BLOCKING).copy(answered = false, code = "error sending request: connect timeout")

            val r = start(f)

            assertEquals(StartupCheck(CheckId.Fdm, CheckState.Err, "check_offline"), r.state.checks.first())
            assertEquals("error sending request: connect timeout", r.state.fdmCode)
        }

    @Test
    fun anFdmCheckThatFailedIsNotConfigured() =
        runTest {
            val f = fixture()
            coEvery { f.engine.fdmCheckNow() } throws PosException.Coded("boom", emptyMap())

            val r = start(f)

            assertEquals(StartupCheck(CheckId.Fdm, CheckState.None, "check_not_configured"), r.state.checks.first())
        }

    @Test
    fun aPrinterThatIsNotConfiguredOrUnreachable() =
        runTest {
            val f = fixture()
            coEvery { f.engine.checkPrinter() } returns false
            coEvery { f.engine.checkKitchenPrinter() } returns null

            val r = start(f)

            val byId = r.state.checks.associateBy { it.id }
            assertEquals(StartupCheck(CheckId.Ticket, CheckState.Err, "check_unreachable"), byId[CheckId.Ticket])
            assertNull("a kitchen printer that is not set has no line", byId[CheckId.Kitchen])
        }

    @Test
    fun aTillWithoutATicketPrinterHasNoLineForIt() =
        runTest {
            val f = fixture()
            coEvery { f.engine.getSettings() } returns settings(printer = null)
            coEvery { f.engine.checkPrinter() } returns false

            assertEquals(listOf(CheckId.Fdm), start(f).state.checks.map { it.id })
            coVerify(exactly = 0) { f.engine.checkPrinter() }
        }

    @Test
    fun theTerminalHasALineOnlyWhenOneIsConfigured() =
        runTest {
            val f = fixture()
            val none = start(f)
            assertNull(none.state.checks.firstOrNull { it.id == CheckId.Terminal })

            val g = fixture()
            coEvery { g.engine.checkPaymentTerminal() } returns terminalStatus()
            val ok = start(g)
            val line = ok.state.checks.single { it.id == CheckId.Terminal }
            assertEquals(StartupCheck(CheckId.Terminal, CheckState.Ok, "check_connected"), line)
            // After the printers, before the mail line.
            assertEquals(
                listOf(CheckId.Fdm, CheckId.Ticket, CheckId.Terminal),
                ok.state.checks.map { it.id },
            )
        }

    @Test
    fun theTerminalStatesAndItsReason() =
        runTest {
            val busy = fixture()
            coEvery { busy.engine.checkPaymentTerminal() } returns terminalStatus(busy = true)
            assertEquals(
                StartupCheck(CheckId.Terminal, CheckState.Warn, "check_payment_busy"),
                start(busy).state.checks.single { it.id == CheckId.Terminal },
            )

            val down = fixture()
            coEvery { down.engine.checkPaymentTerminal() } returns terminalStatus(connected = false, detail = "connection refused")
            val r = start(down)
            assertEquals(
                StartupCheck(CheckId.Terminal, CheckState.Err, "check_unreachable", "connection refused"),
                r.state.checks.single { it.id == CheckId.Terminal },
            )
            // Informative: the users are still there to log in.
            assertTrue(r.state.users.isNotEmpty() || r.state.numpadMode)

            val failed = fixture()
            coEvery { failed.engine.checkPaymentTerminal() } throws PosException.Coded("boom", emptyMap())
            assertNull(start(failed).state.checks.firstOrNull { it.id == CheckId.Terminal })
        }

    @Test
    fun theDevicesAreCheckedAgainEvery30SecondsWhileTheScreenIsShown() =
        runTest {
            val f = fixture()
            coEvery { f.engine.checkPaymentTerminal() } returns terminalStatus()
            coEvery { f.engine.checkPrinter() } returns true
            val r = start(f)
            val polling = launch { r.model.pollChecks() }
            runCurrent()
            assertEquals(CheckState.Ok, r.state.checks.single { it.id == CheckId.Terminal }.state)
            assertEquals(CheckState.Ok, r.state.checks.single { it.id == CheckId.Ticket }.state)

            // The terminal and the printer drop; nothing changes before the tick.
            coEvery { f.engine.checkPaymentTerminal() } returns terminalStatus(connected = false, detail = "connection refused")
            coEvery { f.engine.checkPrinter() } returns false
            advanceTimeBy(PRINTER_POLL_MS - 1)
            runCurrent()
            assertEquals(CheckState.Ok, r.state.checks.single { it.id == CheckId.Terminal }.state)

            advanceTimeBy(1)
            runCurrent()
            val down = r.state.checks.single { it.id == CheckId.Terminal }
            assertEquals(StartupCheck(CheckId.Terminal, CheckState.Err, "check_unreachable", "connection refused"), down)
            assertEquals(CheckState.Err, r.state.checks.single { it.id == CheckId.Ticket }.state)

            // And back.
            coEvery { f.engine.checkPaymentTerminal() } returns terminalStatus()
            advanceTimeBy(PRINTER_POLL_MS)
            runCurrent()
            assertEquals(CheckState.Ok, r.state.checks.single { it.id == CheckId.Terminal }.state)
            polling.cancel()
        }

    @Test
    fun backOnTheScreenAfterALongTimeTheDevicesAreCheckedAtOnce() =
        runTest {
            val f = fixture()
            val r = start(f)
            val polling = launch { r.model.pollChecks() }
            runCurrent()
            polling.cancel()
            // Back after 10 s: the last check still counts, the next one comes at 30 s.
            advanceTimeBy(PRINTER_POLL_MS / 3)
            val back = launch { r.model.pollChecks() }
            runCurrent()
            coVerify(exactly = 1) { f.engine.checkPrinter() }
            advanceTimeBy(PRINTER_POLL_MS - PRINTER_POLL_MS / 3)
            runCurrent()
            coVerify(exactly = 2) { f.engine.checkPrinter() }
            back.cancel()

            // Back after a night: at once.
            advanceTimeBy(PRINTER_POLL_MS * 100)
            val morning = launch { r.model.pollChecks() }
            runCurrent()
            coVerify(exactly = 3) { f.engine.checkPrinter() }
            morning.cancel()
        }

    @Test
    fun theDevicesAreNotCheckedWhenThePollingIsNotRunning() =
        runTest {
            val f = fixture()
            val r = start(f)
            val before = r.state.checks
            coEvery { f.engine.checkPrinter() } returns false
            advanceTimeBy(PRINTER_POLL_MS * 3)
            runCurrent()
            assertEquals(before, r.state.checks)
            coVerify(exactly = 1) { f.engine.checkPrinter() }
        }

    @Test
    fun theTerminalIsNeverCheckedTwiceAtOnce() =
        runTest {
            val f = fixture()
            // The terminal takes 45 s to answer.
            coEvery { f.engine.checkPaymentTerminal() } coAnswers
                {
                    delay(SLOW_TERMINAL_MS)
                    terminalStatus()
                }
            val r = start(f)
            val polling = launch { r.model.pollChecks() }
            // The first check is still waiting at the tick of 30 s: no second probe.
            advanceTimeBy(PRINTER_POLL_MS + 1)
            runCurrent()
            coVerify(exactly = 1) { f.engine.checkPaymentTerminal() }
            // It answered at 45 s; the tick of 60 s probes again.
            advanceTimeBy(PRINTER_POLL_MS)
            runCurrent()
            coVerify(exactly = 2) { f.engine.checkPaymentTerminal() }
            polling.cancel()
            advanceUntilIdle()
        }

    @Test
    fun thereIsNoEmailLineAmongTheChecks() =
        runTest {
            val f = fixture()
            val r = start(f)

            assertTrue(r.state.checks.none { it.id.name == "Mail" })
            coVerify(exactly = 0) { f.engine.checkMailStatus() }
        }

    @Test
    fun hubriseIsCheckedOnlyWhenTheIntegrationIsOn() =
        runTest {
            val off = fixture()
            val offRig = start(off)
            assertNull(offRig.state.checks.firstOrNull { it.id == CheckId.Hubrise })
            coVerify(exactly = 0) { off.engine.onlineOrdersStatus() }

            val on = fixture()
            stubReads(on.engine, hubrise = true)
            val onRig = start(on)
            assertEquals(
                StartupCheck(CheckId.Hubrise, CheckState.Ok, "check_connected"),
                onRig.state.checks.single { it.id == CheckId.Hubrise },
            )
            assertEquals(
                listOf(CheckId.Fdm, CheckId.Ticket, CheckId.Hubrise),
                onRig.state.checks.map { it.id },
            )
        }

    @Test
    fun hubriseNotConnectedIsAWarningAndNoAnswerIsNone() =
        runTest {
            val f = fixture()
            stubReads(f.engine, hubrise = true)
            coEvery { f.engine.onlineOrdersStatus() } returns hubriseInfo(true).copy(authError = true)
            val warn = start(f).state.checks.single { it.id == CheckId.Hubrise }
            assertEquals(StartupCheck(CheckId.Hubrise, CheckState.Warn, "check_not_connected"), warn)

            val g = fixture()
            stubReads(g.engine, hubrise = true)
            coEvery { g.engine.onlineOrdersStatus() } throws PosException.Coded("boom", emptyMap())
            val none = start(g).state.checks.single { it.id == CheckId.Hubrise }
            assertEquals(StartupCheck(CheckId.Hubrise, CheckState.None, "check_not_connected"), none)
        }

    // ── Status sheet (L2) ─────────────────────────────────────────

    @Test
    fun aTapOnACheckOpensItsSheetAndTheFirstRunStampsTheTime() =
        runTest {
            val f = fixture()
            val r = start(f)
            assertNull(r.state.deviceSheet)
            assertTrue(r.state.checks.all { r.state.checkedAt[it.id] != null })

            r.model.openDevice(CheckId.Ticket)
            assertEquals(CheckId.Ticket, r.state.deviceSheet)
            r.model.closeDevice()
            assertNull(r.state.deviceSheet)
        }

    @Test
    fun retryRunsOnlyThatDevicesCheckAgain() =
        runTest {
            val f = fixture()
            coEvery { f.engine.checkPrinter() } returns false
            val r = start(f)
            assertEquals(CheckState.Err, r.state.checks.single { it.id == CheckId.Ticket }.state)
            coVerify(exactly = 1) { f.engine.checkPrinter() }
            coVerify(exactly = 1) { f.engine.checkKitchenPrinter() }

            coEvery { f.engine.checkPrinter() } returns true
            r.model.openDevice(CheckId.Ticket)
            r.model.retryDevice()
            advanceUntilIdle()

            assertEquals(CheckState.Ok, r.state.checks.single { it.id == CheckId.Ticket }.state)
            assertFalse(r.state.deviceBusy)
            coVerify(exactly = 2) { f.engine.checkPrinter() }
            coVerify(exactly = 1) { f.engine.checkKitchenPrinter() }
            // The order of the rows is kept.
            assertEquals(listOf(CheckId.Fdm, CheckId.Ticket), r.state.checks.map { it.id })
        }

    @Test
    fun theFdmRetryKeepsTheCodeOfTheReading() =
        runTest {
            val f = fixture()
            coEvery { f.engine.fdmCheckNow() } returns fdmHealth(FdmSeverity.BLOCKING)
            val r = start(f)
            coEvery { f.engine.fdmCheckNow() } returns fdmHealth(FdmSeverity.INFO)
            r.model.openDevice(CheckId.Fdm)
            r.model.retryDevice()
            advanceUntilIdle()
            assertEquals(CheckState.Ok, r.state.checks.first().state)
            coVerify(exactly = 2) { f.engine.fdmCheckNow() }
        }
}
