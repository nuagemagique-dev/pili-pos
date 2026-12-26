package dev.nuagemagique.pilipos.ui.scaffold

import android.content.Context
import androidx.lifecycle.viewModelScope
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.engine.EngineFixture
import dev.nuagemagique.pilipos.feature.order.OrderRoutes
import dev.nuagemagique.pilipos.feature.order.cartLine
import dev.nuagemagique.pilipos.feature.reports.ReportsRoutes
import dev.nuagemagique.pilipos.feature.settings.SettingsRoutes
import dev.nuagemagique.pilipos.feature.tables.TablesRoutes
import dev.nuagemagique.pilipos.feature.tables.table
import dev.nuagemagique.pilipos.feature.webshop.WebshopRoutes
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.ui.feedback.ToastVariant
import dev.nuagemagique.pilipos.ui.state.EventFeed
import io.mockk.coEvery
import io.mockk.coVerify
import io.mockk.coVerifyOrder
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.cancel
import kotlinx.coroutines.test.TestScope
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
import uniffi.pos_ffi.CreateOrderInput
import uniffi.pos_ffi.IdleLockWarning
import uniffi.pos_ffi.LeaveReason
import uniffi.pos_ffi.LockOutcome
import uniffi.pos_ffi.OrderType
import uniffi.pos_ffi.PosEvent
import uniffi.pos_ffi.PosException
import uniffi.pos_ffi.SlipOutcome
import uniffi.pos_ffi.SocialResult
import uniffi.pos_ffi.TakeawayTag

@OptIn(ExperimentalCoroutinesApi::class)
@Suppress("LargeClass", "TooManyFunctions")
@RunWith(RobolectricTestRunner::class)
class HeaderViewModelTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private fun TestScope.fixture(hubrise: Boolean = false): EngineFixture = scaffoldFixture(tmp.root, hubrise)

    private suspend fun TestScope.start(
        f: EngineFixture,
        area: HeaderArea,
        open: Boolean = true,
    ): ScaffoldRig = startScaffold(f, context, area, open)

    private val refusal = PosException.Coded("pin_wrong", emptyMap())

    // ── State ─────────────────────────────────────────────────────

    @Test
    fun withNobodyLoggedInTheHeaderIsEmptyAndNothingNavigates() =
        runTest {
            val r = start(fixture(), HeaderArea.TABLES, open = false)

            assertEquals("", r.state.userName)
            assertNull(r.state.roleKey)
            assertFalse(r.state.isManager)
            assertNull(r.state.tableNumber)
            assertEquals(emptyList<HeaderEffect>(), r.effects)
        }

    @Test
    fun theStateFollowsTheOperatorAndTheirRole() =
        runTest {
            val r = start(fixture(), HeaderArea.TABLES)

            r.login(admin)
            runCurrent()
            assertEquals("Alice", r.state.userName)
            assertEquals("role_admin", r.state.roleKey)
            assertTrue(r.state.isManager)

            r.login(cashier)
            runCurrent()
            assertEquals("Bob", r.state.userName)
            assertEquals("role_cashier", r.state.roleKey)
            assertFalse(r.state.isManager)
        }

    @Test
    fun theIdleLockWarningOfTheEngineReachesTheHeaderStateAndGoesWhenItEnds() =
        runTest {
            val f = fixture()
            val feed = EventFeed(f)
            val r = start(f, HeaderArea.TABLES)
            r.login(admin)
            runCurrent()
            assertNull(r.state.idleWarning)

            feed.send(PosEvent.IdleLockWarning(IdleLockWarning(30_000L)))
            runCurrent()
            assertEquals(30_000L, r.state.idleWarning?.lockInMs)

            feed.send(PosEvent.IdleLockWarning(IdleLockWarning(null)))
            runCurrent()
            assertNull(r.state.idleWarning)
        }

    @Test
    fun theTableChipIsWrittenWithTheZoneOfThePlan() =
        runTest {
            val r = start(fixture(), HeaderArea.ORDER)
            r.login(admin)
            r.openOrder(order(7, table = 12))
            runCurrent()
            assertEquals("12", r.state.tableLabel)

            r.entry.order().applyTablePlan(
                uniffi.pos_ffi.TablePlan("B 1-20", 20L, "", listOf(uniffi.pos_ffi.TableZone("B", null, (1..20).toList())), emptyList()),
            )
            runCurrent()

            assertEquals("B-12", r.state.tableLabel)
            // The number stays the table's identity.
            assertEquals(12, r.state.tableNumber)
        }

    @Test
    fun theTableNumberShowsOnTheOrderAndCheckoutScreensOnly() =
        runTest {
            val orderScreen = start(fixture(), HeaderArea.ORDER)
            val tablesScreen = HeaderViewModel(orderScreen.entry, HeaderArea.TABLES)
            orderScreen.login(admin)
            orderScreen.openOrder(order(7, table = 12))
            runCurrent()

            assertEquals(12, orderScreen.state.tableNumber)
            assertTrue(orderScreen.state.dineInOrder)
            assertTrue(orderScreen.state.tablesActive)
            assertFalse(orderScreen.state.takeawayActive)
            assertNull(tablesScreen.state.value.tableNumber)
            assertTrue(tablesScreen.state.value.tablesActive)
        }

    @Test
    fun aTakeawayOrderMarksTheTakeawayButtonAndShowsNoTable() =
        runTest {
            val r = start(fixture(), HeaderArea.ORDER)
            r.login(admin)
            r.openOrder(order(8))
            runCurrent()

            assertNull(r.state.tableNumber)
            assertTrue(r.state.takeawayActive)
            assertFalse(r.state.tablesActive)
        }

    @Test
    fun theOnlineOrdersButtonFollowsTheHubriseSwitchAndTheBadgeTheWaitingOrders() =
        runTest {
            val withoutHubrise = start(fixture(), HeaderArea.TABLES)
            assertFalse(withoutHubrise.state.hubriseVisible)

            val f = fixture(hubrise = true)
            val r = start(f, HeaderArea.TABLES)
            runCurrent()

            assertTrue(r.state.hubriseVisible)
            assertEquals(0, r.state.pendingOrders)
        }

    @Test
    fun theLateOnlineOrdersAreCountedForALoggedInOperatorOnly() =
        runTest {
            val at = java.time.Instant.parse("2026-10-09T10:00:00Z")
            val f = fixture(hubrise = true)
            coEvery { f.engine.hubriseListWebshopOrders() } returns
                listOf(lateWebshopOrder(1, 6, at), lateWebshopOrder(2, 4, at), lateWebshopOrder(3, 30, at, hubriseStatus = "accepted"))
            val r = start(f, HeaderArea.TABLES)
            r.model.lateNow = { at }
            runCurrent()
            assertEquals(0, r.state.lateOrders)
            assertEquals(0, r.state.waitingOrders)

            r.login(admin)
            runCurrent()
            assertEquals(1, r.state.lateOrders)
            assertEquals(2, r.state.waitingOrders)
            // The clock of the late orders never stops by itself: end it, or the test would wait for it forever.
            r.model.viewModelScope.cancel()
        }

    @Test
    fun theOnlyWaitingOrderGivesTheTimeToAnswerBy() =
        runTest {
            val at = java.time.Instant.parse("2026-10-09T10:00:00Z")
            val f = fixture(hubrise = true)
            val order = lateWebshopOrder(1, 1, at).copy(answerBy = "2026-10-09T10:02:00Z")
            coEvery { f.engine.hubriseListWebshopOrders() } returns listOf(order)
            val r = start(f, HeaderArea.CHECKOUT)
            r.model.lateNow = { at }
            r.login(admin)
            runCurrent()

            assertEquals(1, r.state.waitingOrders)
            assertEquals(java.time.Instant.parse("2026-10-09T10:02:00Z"), r.state.answerBy)
            r.model.viewModelScope.cancel()
        }

    @Test
    fun anOnlineOrderAtTheCheckoutShowsNeitherTableNorTakeaway() =
        runTest {
            val f = fixture(hubrise = true)
            val r = start(f, HeaderArea.CHECKOUT)
            r.login(admin)
            coEvery { f.engine.getOrder(7) } returns order(7, table = 12)
            runCurrent()

            r.order.beginOnlineCollect(7, uniffi.pos_ffi.PaymentMethod.CASH)
            runCurrent()

            assertTrue(r.state.onlineCollect)
            assertNull(r.state.tableNumber)
            assertFalse(r.state.dineInOrder)
            assertFalse(r.state.tablesActive)
            assertFalse(r.state.canMoveTable)
        }

    // ── Workspaces and the leave guard ────────────────────────────

    @Test
    fun tablesFromTheOrderScreenRegistersTheOrderFirst() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.ORDER)
            r.login(admin)
            r.openOrder(order(7, table = 3))

            r.model.goTables()
            runCurrent()

            coVerify(exactly = 1) { f.engine.leaveOrder(7, LeaveReason.NAVIGATE) }
            assertEquals(listOf<HeaderEffect>(HeaderEffect.Navigate(TablesRoutes.TABLES)), r.effects)
        }

    @Test
    fun aRefusedLeaveKeepsTheOperatorOnTheScreenAndShowsTheRegistrationError() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.ORDER)
            r.login(admin)
            r.openOrder(order(7, table = 3))
            coEvery { f.engine.leaveOrder(7, LeaveReason.NAVIGATE) } throws refusal

            r.model.goTables()
            runCurrent()

            assertEquals(emptyList<HeaderEffect>(), r.effects)
            val toast = r.lastToast()
            assertEquals(ToastVariant.Error, toast.variant)
            val reason = r.errorTexts.describe(refusal, AppLanguage.FR)
            assertEquals(r.text("order_register_failed") + " : " + reason, toast.message)
            // Still on the order: it is the current one and the guard can be tried again.
            assertEquals(7L, r.order.current.value?.id)

            coEvery { f.engine.leaveOrder(7, LeaveReason.NAVIGATE) } returns SlipOutcome.NOTHING_TO_PRINT
            r.model.goTables()
            runCurrent()
            assertEquals(listOf<HeaderEffect>(HeaderEffect.Navigate(TablesRoutes.TABLES)), r.effects)
        }

    @Test
    fun theRefusalToastStaysUntilItIsTapped() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.CHECKOUT)
            r.login(admin)
            r.openOrder(order(7, table = 3))
            coEvery { f.engine.leaveOrder(any(), any()) } throws refusal

            r.model.goTables()
            runCurrent()
            assertEquals(1, r.toasts.toasts.value.size)

            testScheduler.advanceTimeBy(REGISTER_FAILED_TOAST_MS + 60_000L)
            runCurrent()
            assertEquals(1, r.toasts.toasts.value.size)
            r.toasts.dismiss(r.lastToast().id)
            assertEquals(0, r.toasts.toasts.value.size)
        }

    @Test
    fun tablesFromTheTablesScreenDoesNothing() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.TABLES)
            r.login(admin)

            r.model.goTables()
            runCurrent()

            assertEquals(emptyList<HeaderEffect>(), r.effects)
            coVerify(exactly = 0) { f.engine.leaveOrder(any(), any()) }
        }

    @Test
    fun backFromTheOrderScreenRegistersTheOrderThenGoesToTables() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.ORDER)
            r.login(admin)
            r.openOrder(order(7, table = 3))

            r.model.back()
            runCurrent()

            coVerify(exactly = 1) { f.engine.leaveOrder(7, LeaveReason.NAVIGATE) }
            assertEquals(listOf<HeaderEffect>(HeaderEffect.Navigate(TablesRoutes.TABLES)), r.effects)
        }

    @Test
    fun backFromTheCheckoutWhoseLeaveIsRefusedStaysOnTheScreen() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.CHECKOUT)
            r.login(admin)
            r.openOrder(order(7, table = 3))
            coEvery { f.engine.leaveOrder(7, LeaveReason.NAVIGATE) } throws refusal

            r.model.back()
            runCurrent()

            assertEquals(emptyList<HeaderEffect>(), r.effects)
            assertEquals(ToastVariant.Error, r.lastToast().variant)
            assertEquals(7L, r.order.current.value?.id)
        }

    @Test
    fun backOnTablesDoesNothing() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.TABLES)
            r.login(admin)

            r.model.back()
            runCurrent()

            assertEquals(emptyList<HeaderEffect>(), r.effects)
            coVerify(exactly = 0) { f.engine.leaveOrder(any(), any()) }
        }

    @Test
    fun backFromTheReportsGoesToTables() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.REPORTS)
            r.login(admin)

            r.model.back()
            runCurrent()

            assertEquals(listOf<HeaderEffect>(HeaderEffect.Navigate(TablesRoutes.TABLES)), r.effects)
            coVerify(exactly = 0) { f.engine.leaveOrder(any(), any()) }
        }

    @Test
    fun leavingAnAreaWithoutAnOrderNeverTouchesTheEngine() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.ORDER)
            r.login(admin)

            r.model.goTables()
            runCurrent()

            coVerify(exactly = 0) { f.engine.leaveOrder(any(), any()) }
            assertEquals(listOf<HeaderEffect>(HeaderEffect.Navigate(TablesRoutes.TABLES)), r.effects)
        }

    @Test
    fun reportsAndSettingsAreForManagersOnly() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.TABLES)
            r.login(cashier)

            r.model.goReports()
            r.model.goSettings()
            runCurrent()
            assertEquals(emptyList<HeaderEffect>(), r.effects)

            r.login(admin)
            r.model.goReports()
            runCurrent()
            r.model.goSettings()
            runCurrent()
            assertEquals(
                listOf<HeaderEffect>(HeaderEffect.Navigate(ReportsRoutes.REPORTS), HeaderEffect.Navigate(SettingsRoutes.SETTINGS)),
                r.effects,
            )
        }

    @Test
    fun theOnlineOrdersButtonOpensTheBoardOnlyWhileHubriseIsVisible() =
        runTest {
            val hidden = start(fixture(), HeaderArea.TABLES)
            hidden.login(admin)
            hidden.model.goOnlineOrders()
            runCurrent()
            assertEquals(emptyList<HeaderEffect>(), hidden.effects)

            val shown = start(fixture(hubrise = true), HeaderArea.TABLES)
            shown.login(admin)
            runCurrent()
            shown.model.goOnlineOrders()
            runCurrent()
            assertEquals(listOf<HeaderEffect>(HeaderEffect.Navigate(WebshopRoutes.WEBSHOP)), shown.effects)
        }

    @Test
    fun aSecondTapWhileTheFirstIsRunningIsIgnored() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.ORDER)
            r.login(admin)
            r.openOrder(order(7, table = 3))
            val gate = CompletableDeferred<SlipOutcome>()
            coEvery { f.engine.leaveOrder(7, LeaveReason.NAVIGATE) } coAnswers { gate.await() }

            r.model.goTables()
            runCurrent()
            r.model.goTables()
            runCurrent()
            gate.complete(SlipOutcome.NOTHING_TO_PRINT)
            runCurrent()

            coVerify(exactly = 1) { f.engine.leaveOrder(7, LeaveReason.NAVIGATE) }
            assertEquals(1, r.effects.size)
        }

    // ── New takeaway ──────────────────────────────────────────────

    @Test
    fun aNewTakeawayRegistersTheOrderInHandStartsOneAndOpensIt() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.TABLES)
            r.login(admin)
            r.openOrder(order(7, table = 3))
            coEvery { f.engine.createOrder(CreateOrderInput(OrderType.TAKEAWAY, null, ADMIN_INSZ)) } returns order(9)

            r.model.newTakeaway()
            runCurrent()

            coVerifyOrder {
                f.engine.leaveOrder(7, LeaveReason.SWITCH_ORDER)
                f.engine.createOrder(CreateOrderInput(OrderType.TAKEAWAY, null, ADMIN_INSZ))
            }
            assertEquals(listOf<HeaderEffect>(HeaderEffect.Navigate(OrderRoutes.order(9))), r.effects)
        }

    @Test
    fun aNewTakeawayWithoutAnOrderInHandStartsAtOnce() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.TABLES)
            r.login(admin)
            coEvery { f.engine.createOrder(CreateOrderInput(OrderType.TAKEAWAY, null, ADMIN_INSZ)) } returns order(9)

            r.model.newTakeaway()
            runCurrent()

            coVerify(exactly = 0) { f.engine.leaveOrder(any(), any()) }
            assertEquals(listOf<HeaderEffect>(HeaderEffect.Navigate(OrderRoutes.order(9))), r.effects)
        }

    @Test
    fun aSecondTapOnTheTakeawayAlreadyOpenDoesNotReplaceTheCart() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.ORDER)
            r.login(admin)
            r.openOrder(order(9))

            r.model.newTakeaway()
            runCurrent()

            coVerify(exactly = 0) { f.engine.createOrder(any()) }
            assertEquals(emptyList<HeaderEffect>(), r.effects)
        }

    @Test
    fun aNewTakeawayWhoseRegistrationIsRefusedStartsNothing() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.ORDER)
            r.login(admin)
            r.openOrder(order(7, table = 3))
            coEvery { f.engine.leaveOrder(7, LeaveReason.SWITCH_ORDER) } throws refusal

            r.model.newTakeaway()
            runCurrent()

            coVerify(exactly = 0) { f.engine.createOrder(any()) }
            assertEquals(emptyList<HeaderEffect>(), r.effects)
            assertTrue(r.lastToast().message.startsWith(r.text("order_register_failed") + " : "))
        }

    @Test
    fun aNewTakeawayThatCannotStartShowsTheErrorAndStays() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.TABLES)
            r.login(admin)
            coEvery { f.engine.createOrder(any()) } throws refusal

            r.model.newTakeaway()
            runCurrent()

            assertEquals(emptyList<HeaderEffect>(), r.effects)
            assertEquals(r.errorTexts.describe(refusal, AppLanguage.FR), r.lastToast().message)
            assertEquals(ToastVariant.Error, r.lastToast().variant)
        }

    @Test
    fun aNewTakeawayWithNobodyLoggedInDoesNothing() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.TABLES)

            r.model.newTakeaway()
            runCurrent()

            coVerify(exactly = 0) { f.engine.createOrder(any()) }
            assertEquals(emptyList<HeaderEffect>(), r.effects)
        }

    // ── Moving the table (UX audit C8) ────────────────────────────

    private val movedTo9 =
        uniffi.pos_ffi.TableTransferResult(7L, 12, 9, SlipOutcome.PRINTED, SlipOutcome.PRINTED)

    private fun cartLine7() = listOf(cartLine(1, 10, "Maki saumon"))

    @Test
    fun theTableChipIsMovableOnlyForAnOpenDineInOrderWithLines() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.ORDER)
            r.login(admin)
            r.openOrder(order(7, table = 12))
            runCurrent()
            assertFalse("no line yet", r.state.canMoveTable)

            coEvery { f.engine.listCartLines(7L) } returns cartLine7()
            r.order.loadOrder(7L)
            runCurrent()
            assertTrue(r.state.canMoveTable)

            r.openOrder(order(8))
            runCurrent()
            assertFalse("a takeaway has no table to move", r.state.canMoveTable)
        }

    @Test
    fun openingThePickerListsTheOtherTablesAndTappingAFreeOneMovesTheOrderAtOnce() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.ORDER)
            r.login(admin)
            coEvery { f.engine.listCartLines(7L) } returns cartLine7()
            r.openOrder(order(7, table = 12))
            val busy = table(4, orderId = 44L, lines = 1, totalCents = 900)
            val free12 = table(12)
            val free9 = table(9)
            coEvery { f.engine.listTables() } returns listOf(busy, free12, free9)
            coEvery { f.engine.transferTable(7L, 9) } returns movedTo9
            runCurrent()

            r.model.openTablePicker()
            runCurrent()
            assertEquals(listOf(busy, free9), r.state.tablePicker)

            r.model.pickTable(9)
            runCurrent()

            coVerify(exactly = 1) { f.engine.transferTable(7L, 9) }
            assertNull(r.state.tablePicker)
            assertEquals("Table 12 déplacée en 9", r.lastToast().message)
            assertEquals("Annuler", r.lastToast().action?.label)
        }

    @Test
    fun closingThePickerMovesNothingAndARefusedMoveShowsTheError() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.ORDER)
            r.login(admin)
            coEvery { f.engine.listCartLines(7L) } returns cartLine7()
            r.openOrder(order(7, table = 12))
            coEvery { f.engine.listTables() } returns listOf(table(9))
            runCurrent()
            r.model.openTablePicker()
            runCurrent()

            r.model.closeTablePicker()
            assertNull(r.state.tablePicker)
            coVerify(exactly = 0) { f.engine.transferTable(any(), any()) }

            coEvery { f.engine.transferTable(any(), any()) } throws PosException.Coded("table_transfer_target_busy", emptyMap())
            r.model.openTablePicker()
            runCurrent()
            r.model.pickTable(9)
            runCurrent()

            assertEquals(ToastVariant.Error, r.lastToast().variant)
            assertNull(r.lastToast().action)
        }

    @Test
    fun aRefusalToReadThePlanShowsTheErrorAndOpensNoPicker() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.ORDER)
            r.login(admin)
            coEvery { f.engine.listCartLines(7L) } returns cartLine7()
            r.openOrder(order(7, table = 12))
            coEvery { f.engine.listTables() } throws refusal
            runCurrent()

            r.model.openTablePicker()
            runCurrent()

            assertNull(r.state.tablePicker)
            assertEquals(ToastVariant.Error, r.lastToast().variant)
        }

    @Test
    fun thePickerDoesNotOpenForAnOrderWithoutLines() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.ORDER)
            r.login(admin)
            r.openOrder(order(7, table = 12))
            runCurrent()

            r.model.openTablePicker()
            runCurrent()

            assertNull(r.state.tablePicker)
            coVerify(exactly = 0) { f.engine.listTables() }
        }

    // ── Lock ──────────────────────────────────────────────────────

    @Test
    fun lockLocksThroughTheEngineThenForgetsTheOrderThenGoesToLogin() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.ORDER)
            r.login(admin)
            r.openOrder(order(7, table = 3))

            r.model.lock()
            runCurrent()

            coVerify(exactly = 1) { f.engine.lockSession() }
            // The engine registers the order itself while the session is open: no leave from the header.
            coVerify(exactly = 0) { f.engine.leaveOrder(any(), any()) }
            assertNull(r.order.current.value)
            assertNull(r.session.currentUser.value)
            assertEquals(listOf<HeaderEffect>(HeaderEffect.ToLogin), r.effects)
            assertEquals(0, r.toasts.toasts.value.size)
        }

    @Test
    fun lockShowsTheOrderErrorTheEngineReturnsAndStillLocks() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.ORDER)
            r.login(admin)
            r.openOrder(order(7, table = 3))
            coEvery { f.engine.lockSession() } returns LockOutcome(orderError = "pin_locked|seconds=30")

            r.model.lock()
            runCurrent()

            val toast = r.lastToast()
            assertEquals(ToastVariant.Error, toast.variant)
            assertEquals(
                r.text("order_register_failed") + " : " + r.errorTexts.describe("pin_locked|seconds=30", AppLanguage.FR),
                toast.message,
            )
            assertNull(r.order.current.value)
            assertEquals(listOf<HeaderEffect>(HeaderEffect.ToLogin), r.effects)
        }

    @Test
    fun lockStillGoesToLoginWhenTheEngineIsClosed() =
        runTest {
            val r = start(fixture(), HeaderArea.TABLES, open = false)

            r.model.lock()
            runCurrent()

            assertEquals(listOf<HeaderEffect>(HeaderEffect.ToLogin), r.effects)
        }

    @Test
    fun lockClearsTheOrderOnlyAfterTheEngineAnswered() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.ORDER)
            r.login(admin)
            r.openOrder(order(7, table = 3))
            val gate = CompletableDeferred<LockOutcome>()
            coEvery { f.engine.lockSession() } coAnswers { gate.await() }

            r.model.lock()
            runCurrent()
            assertEquals(7L, r.order.current.value?.id)
            assertEquals(emptyList<HeaderEffect>(), r.effects)

            gate.complete(LockOutcome(orderError = null))
            runCurrent()
            assertNull(r.order.current.value)
            assertEquals(listOf<HeaderEffect>(HeaderEffect.ToLogin), r.effects)
        }

    // ── User menu (UX audit L1, R5) ───────────────────────────────

    @Test
    fun theUserMenuOpensAndClosesOnlyWithAnOperator() =
        runTest {
            val r = start(fixture(), HeaderArea.TABLES)

            r.model.openUserMenu()
            runCurrent()
            assertFalse(r.state.userMenuOpen)

            r.login(admin)
            r.model.openUserMenu()
            runCurrent()
            assertTrue(r.state.userMenuOpen)

            r.model.closeUserMenu()
            runCurrent()
            assertFalse(r.state.userMenuOpen)
        }

    @Test
    fun changeMyPinClosesTheMenuAndOpensTheOwnPinDialog() =
        runTest {
            val r = start(fixture(), HeaderArea.TABLES)
            r.login(admin)
            r.model.openUserMenu()
            runCurrent()

            r.model.openPin()
            runCurrent()

            assertFalse(r.state.userMenuOpen)
            assertTrue(r.state.pinOpen)
        }

    @Test
    fun lockFromTheMenuClosesItAndLocks() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.TABLES)
            r.login(admin)
            r.model.openUserMenu()
            runCurrent()

            r.model.lock()
            runCurrent()

            assertFalse(r.state.userMenuOpen)
            coVerify(exactly = 1) { f.engine.lockSession() }
            assertEquals(listOf<HeaderEffect>(HeaderEffect.ToLogin), r.effects)
        }

    @Test
    fun theFirstTapOnEndOfShiftOnlyArmsItAndSignsNothing() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.TABLES)
            r.login(admin)
            r.model.openUserMenu()
            runCurrent()

            r.model.tapEndShift()
            runCurrent()

            assertTrue(r.state.endShiftArmed)
            assertTrue(r.state.userMenuOpen)
            coVerify(exactly = 0) { f.engine.workOut(any()) }
            coVerify(exactly = 0) { f.engine.lockSession() }
            assertEquals(emptyList<HeaderEffect>(), r.effects)
        }

    @Test
    fun theArmedEndOfShiftIsBackToItsFirstLabelAfterFiveSeconds() =
        runTest {
            val r = start(fixture(), HeaderArea.TABLES)
            r.login(admin)
            r.model.openUserMenu()
            r.model.tapEndShift()
            runCurrent()
            assertTrue(r.state.endShiftArmed)

            testScheduler.advanceTimeBy(END_SHIFT_ARM_MS - 1)
            runCurrent()
            assertTrue(r.state.endShiftArmed)

            testScheduler.advanceTimeBy(2)
            runCurrent()
            assertFalse(r.state.endShiftArmed)
        }

    @Test
    fun closingTheMenuDisarmsTheEndOfShift() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.TABLES)
            r.login(admin)
            r.model.openUserMenu()
            r.model.tapEndShift()
            runCurrent()

            r.model.closeUserMenu()
            r.model.openUserMenu()
            r.model.tapEndShift()
            runCurrent()

            // The tap after reopening only armed it again.
            assertTrue(r.state.endShiftArmed)
            coVerify(exactly = 0) { f.engine.workOut(any()) }
        }

    @Test
    fun theSecondTapSignsTheClockOutOfTheOperatorWithoutAPinThenLocksAndGoesToLogin() =
        runTest {
            val f = fixture()
            coEvery { f.engine.workOut(ADMIN_INSZ) } returns SocialResult(true, null)
            val r = start(f, HeaderArea.TABLES)
            r.login(admin)
            r.model.openUserMenu()
            r.model.tapEndShift()
            runCurrent()

            r.model.tapEndShift()
            runCurrent()

            coVerifyOrder {
                f.engine.workOut(ADMIN_INSZ)
                f.engine.lockSession()
            }
            coVerify(exactly = 0) { f.engine.endShift(any(), any()) }
            assertFalse(r.state.userMenuOpen)
            assertFalse(r.state.endShiftArmed)
            assertNull(r.session.currentUser.value)
            assertEquals(listOf<HeaderEffect>(HeaderEffect.ToLogin), r.effects)
            assertEquals(ToastVariant.Success, r.lastToast().variant)
            assertEquals(r.text("shift_ended", mapOf("name" to "Alice")), r.lastToast().message)
        }

    @Test
    fun theOrderInHandIsRegisteredBeforeTheClockOut() =
        runTest {
            val f = fixture()
            coEvery { f.engine.workOut(ADMIN_INSZ) } returns SocialResult(true, null)
            val r = start(f, HeaderArea.ORDER)
            r.login(admin)
            r.openOrder(order(7, table = 3))
            r.model.openUserMenu()
            r.model.tapEndShift()
            r.model.tapEndShift()
            runCurrent()

            coVerifyOrder {
                f.engine.leaveOrder(7, LeaveReason.NAVIGATE)
                f.engine.workOut(ADMIN_INSZ)
                f.engine.lockSession()
            }
            assertNull(r.order.current.value)
        }

    @Test
    fun anUnregisteredClockOutIsShownAndTheTillStillLocks() =
        runTest {
            val f = fixture()
            coEvery { f.engine.workOut(ADMIN_INSZ) } returns SocialResult(false, "FDM_ANSWER_PENDING")
            val r = start(f, HeaderArea.TABLES)
            r.login(admin)
            r.model.openUserMenu()
            r.model.tapEndShift()
            r.model.tapEndShift()
            runCurrent()

            val toast = r.lastToast()
            assertEquals(ToastVariant.Error, toast.variant)
            assertTrue(toast.message.startsWith(r.text("presence_failed") + " : "))
            coVerify(exactly = 1) { f.engine.lockSession() }
            assertEquals(listOf<HeaderEffect>(HeaderEffect.ToLogin), r.effects)
        }

    @Test
    fun aRefusedClockOutIsShownAndTheTillStillLocks() =
        runTest {
            val f = fixture()
            coEvery { f.engine.workOut(ADMIN_INSZ) } throws refusal
            val r = start(f, HeaderArea.TABLES)
            r.login(admin)
            r.model.openUserMenu()
            r.model.tapEndShift()
            r.model.tapEndShift()
            runCurrent()

            assertEquals(ToastVariant.Error, r.lastToast().variant)
            assertEquals(
                r.text("presence_failed") + " : " + r.errorTexts.describe(refusal, AppLanguage.FR),
                r.lastToast().message,
            )
            coVerify(exactly = 1) { f.engine.lockSession() }
            assertEquals(listOf<HeaderEffect>(HeaderEffect.ToLogin), r.effects)
        }

    @Test
    fun theLanguageRowKeepsTheChoiceForThisOperatorAndAppliesItAtOnce() =
        runTest {
            val r = start(fixture(), HeaderArea.TABLES)
            r.login(admin)
            val settings = r.entry.settings()
            settings.applyUser(ADMIN_INSZ)
            r.model.openUserMenu()
            runCurrent()
            assertEquals(AppLanguage.FR, r.state.language)

            r.model.pickLanguage(AppLanguage.ZH)
            runCurrent()

            assertEquals(AppLanguage.ZH, r.state.language)
            assertEquals(AppLanguage.ZH, settings.language.value)
            assertEquals(AppLanguage.ZH, settings.userLanguages.value[ADMIN_INSZ])
            // The terminal default is untouched.
            assertEquals(AppLanguage.FR, settings.terminalLanguage.value)
        }

    // ── Own PIN ───────────────────────────────────────────────────

    @Test
    fun theUserButtonOpensTheOwnPinDialogOnlyWithAnOperator() =
        runTest {
            val r = start(fixture(), HeaderArea.TABLES)

            r.model.openPin()
            runCurrent()
            assertFalse(r.state.pinOpen)

            r.login(admin)
            r.model.openPin()
            runCurrent()
            assertTrue(r.state.pinOpen)

            r.model.closePin()
            runCurrent()
            assertFalse(r.state.pinOpen)
        }

    @Test
    fun theOwnPinIsConfirmedWithTheCurrentOneAndAToast() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.TABLES)
            r.login(admin)
            coEvery { f.engine.setPin(ADMIN_INSZ, "4321", "1234") } returns Unit

            r.model.submitPin("4321")
            runCurrent()
            assertTrue(r.state.pinConfirming)
            coVerify(exactly = 0) { f.engine.setPin(any(), any(), any()) }
            r.model.submitCurrentPin("1234")
            runCurrent()

            coVerify(exactly = 1) { f.engine.setPin(ADMIN_INSZ, "4321", "1234") }
            assertEquals(r.text("pin_changed"), r.lastToast().message)
            assertEquals(ToastVariant.Success, r.lastToast().variant)
        }

    @Test
    fun aRefusedPinPropagatesToTheDialog() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.TABLES)
            r.login(admin)
            coEvery { f.engine.setPin(any(), any(), any()) } throws refusal

            r.model.submitPin("4321")

            var failure: Throwable? = null
            try {
                r.model.submitCurrentPin("0000")
            } catch (e: PosException) {
                failure = e
            }

            assertEquals(refusal, failure)
            assertEquals(r.errorTexts.describe(refusal, AppLanguage.FR), r.model.describeError(refusal))
            assertEquals(0, r.toasts.toasts.value.size)
        }

    // ── Numbered takeaway (UX audit T2) ───────────────────────────

    private fun tag(
        name: String? = null,
        phone: String? = null,
    ) = TakeawayTag(orderId = 8, day = "2026-10-09", number = 61, label = "E-61", customerName = name, customerPhone = phone)

    @Test
    fun aTakeawayShowsItsNumberAndItsCustomerInTheHeaderState() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.ORDER)
            r.login(admin)
            coEvery { f.engine.getTakeawayTag(8) } returns tag(name = "Dupont", phone = "0470 12 34 56")
            r.openOrder(order(8))
            runCurrent()

            assertEquals("E-61", r.state.takeawayLabel)
            assertEquals("Dupont", r.state.customerName)
            assertEquals("0470 12 34 56", r.state.customerPhone)
            assertTrue(r.state.customerEditable)
            assertTrue(r.state.hasCustomer)
        }

    @Test
    fun aTableShowsNoTakeawayNumberAndOffersNoCustomer() =
        runTest {
            val r = start(fixture(), HeaderArea.ORDER)
            r.login(admin)
            r.openOrder(order(7, table = 3))
            runCurrent()

            assertNull(r.state.takeawayLabel)
            assertFalse(r.state.customerEditable)
            r.model.openCustomer()
            assertNull(r.state.customerStep)
        }

    @Test
    fun theNameStepOpensThenSavesAtOnceAndThePhoneStepFollows() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.ORDER)
            r.login(admin)
            coEvery { f.engine.getTakeawayTag(8) } returns tag()
            r.openOrder(order(8))
            runCurrent()
            coEvery { f.engine.setTakeawayCustomer(8, "Dupont", null) } returns tag(name = "Dupont")

            r.model.openCustomer()
            runCurrent()
            assertEquals(CustomerStep.NAME, r.state.customerStep)

            r.model.submitCustomerName("Dupont")
            runCurrent()

            coVerify(exactly = 1) { f.engine.setTakeawayCustomer(8, "Dupont", null) }
            assertEquals(CustomerStep.PHONE, r.state.customerStep)
            assertEquals("Dupont", r.state.customerName)
        }

    @Test
    fun theTypedPhoneIsSavedInGroupsWithTheNameKept() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.ORDER)
            r.login(admin)
            coEvery { f.engine.getTakeawayTag(8) } returns tag(name = "Dupont")
            r.openOrder(order(8))
            runCurrent()
            coEvery { f.engine.setTakeawayCustomer(8, "Dupont", "0470 12 34 56") } returns tag("Dupont", "0470 12 34 56")

            r.model.submitCustomerPhone("0470123456")
            runCurrent()

            coVerify(exactly = 1) { f.engine.setTakeawayCustomer(8, "Dupont", "0470 12 34 56") }
            assertNull(r.state.customerStep)
            assertEquals("0470 12 34 56", r.state.customerPhone)
        }

    @Test
    fun anEmptyPhoneClearsItAndSkippingLeavesEverythingAsItWas() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.ORDER)
            r.login(admin)
            coEvery { f.engine.getTakeawayTag(8) } returns tag(name = "Dupont", phone = "0470 12 34 56")
            r.openOrder(order(8))
            runCurrent()
            coEvery { f.engine.setTakeawayCustomer(8, "Dupont", null) } returns tag(name = "Dupont")

            r.model.openCustomer()
            r.model.closeCustomer()
            runCurrent()
            assertNull(r.state.customerStep)
            coVerify(exactly = 0) { f.engine.setTakeawayCustomer(any(), any(), any()) }

            r.model.submitCustomerPhone("")
            runCurrent()
            coVerify(exactly = 1) { f.engine.setTakeawayCustomer(8, "Dupont", null) }
            assertNull(r.state.customerPhone)
        }

    @Test
    fun aRefusedNameStaysOnTheNameStepsWayOutAndKeepsTheOldName() =
        runTest {
            val f = fixture()
            val r = start(f, HeaderArea.ORDER)
            r.login(admin)
            coEvery { f.engine.getTakeawayTag(8) } returns tag(name = "Dupont")
            r.openOrder(order(8))
            runCurrent()
            coEvery { f.engine.setTakeawayCustomer(8, any(), any()) } throws PosException.Coded("takeaway_name_invalid", emptyMap())

            r.model.submitCustomerName("Durand")
            runCurrent()

            assertNull(r.state.customerStep)
            assertEquals("Dupont", r.state.customerName)
        }
}
