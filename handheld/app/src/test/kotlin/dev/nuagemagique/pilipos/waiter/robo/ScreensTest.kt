package dev.nuagemagique.pilipos.waiter.robo

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.test.core.app.ApplicationProvider
import com.github.takahirom.roborazzi.captureRoboImage
import dev.nuagemagique.pilipos.waiter.Samples
import dev.nuagemagique.pilipos.waiter.core.DraftState
import dev.nuagemagique.pilipos.waiter.core.PaymentStep
import dev.nuagemagique.pilipos.waiter.core.PaymentView
import dev.nuagemagique.pilipos.waiter.core.Phase
import dev.nuagemagique.pilipos.waiter.core.PrintKind
import dev.nuagemagique.pilipos.waiter.core.PrintState
import dev.nuagemagique.pilipos.waiter.core.SlipState
import dev.nuagemagique.pilipos.waiter.core.TableBusy
import dev.nuagemagique.pilipos.waiter.core.TableView
import dev.nuagemagique.pilipos.waiter.data.AppState
import dev.nuagemagique.pilipos.waiter.data.LockReason
import dev.nuagemagique.pilipos.waiter.data.MenuState
import dev.nuagemagique.pilipos.waiter.data.PlanState
import dev.nuagemagique.pilipos.waiter.data.TableState
import dev.nuagemagique.pilipos.waiter.feature.account.AccountActions
import dev.nuagemagique.pilipos.waiter.feature.account.AccountSheet
import dev.nuagemagique.pilipos.waiter.feature.account.DeviceCheck
import dev.nuagemagique.pilipos.waiter.feature.login.LoginState
import dev.nuagemagique.pilipos.waiter.feature.login.StaffScreen
import dev.nuagemagique.pilipos.waiter.feature.menu.MenuActions
import dev.nuagemagique.pilipos.waiter.feature.menu.MenuScreen
import dev.nuagemagique.pilipos.waiter.feature.menu.NoteSheet
import dev.nuagemagique.pilipos.waiter.feature.menu.OptionPicks
import dev.nuagemagique.pilipos.waiter.feature.menu.OptionsSheet
import dev.nuagemagique.pilipos.waiter.feature.menu.SearchScreen
import dev.nuagemagique.pilipos.waiter.feature.order.DeskState
import dev.nuagemagique.pilipos.waiter.feature.order.OrderActions
import dev.nuagemagique.pilipos.waiter.feature.order.OrderScreen
import dev.nuagemagique.pilipos.waiter.feature.order.OrderUi
import dev.nuagemagique.pilipos.waiter.feature.pairing.CameraAccess
import dev.nuagemagique.pilipos.waiter.feature.pairing.PairingActions
import dev.nuagemagique.pilipos.waiter.feature.pairing.PairingScreen
import dev.nuagemagique.pilipos.waiter.feature.pairing.PairingState
import dev.nuagemagique.pilipos.waiter.feature.pairing.PairingStep
import dev.nuagemagique.pilipos.waiter.feature.payment.PaymentActions
import dev.nuagemagique.pilipos.waiter.feature.payment.PaymentScreen
import dev.nuagemagique.pilipos.waiter.feature.shell.BrokenScreen
import dev.nuagemagique.pilipos.waiter.feature.shell.UpdateScreen
import dev.nuagemagique.pilipos.waiter.feature.shell.laterBanner
import dev.nuagemagique.pilipos.waiter.feature.shell.lightOf
import dev.nuagemagique.pilipos.waiter.feature.shell.urgentBanner
import dev.nuagemagique.pilipos.waiter.feature.tables.TablesScreen
import dev.nuagemagique.pilipos.waiter.feature.ticket.TicketScreen
import dev.nuagemagique.pilipos.waiter.feature.ticket.UnsureScreen
import dev.nuagemagique.pilipos.waiter.i18n.AppLanguage
import dev.nuagemagique.pilipos.waiter.i18n.LocalLanguage
import dev.nuagemagique.pilipos.waiter.i18n.LocalTexts
import dev.nuagemagique.pilipos.waiter.i18n.ResourceTexts
import dev.nuagemagique.pilipos.waiter.payment.ChargeRequest
import dev.nuagemagique.pilipos.waiter.payment.PaymentState
import dev.nuagemagique.pilipos.waiter.printer.PrinterState
import dev.nuagemagique.pilipos.waiter.printer.TicketState
import dev.nuagemagique.pilipos.waiter.ui.components.Shell
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme
import dev.nuagemagique.pilipos.waiter.ui.theme.WaiterDensity
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The states of the screens that the service flow does not pass, named like the frames of the mock-ups. */
@RunWith(RobolectricTestRunner::class)
@Config(application = android.app.Application::class, qualifiers = "fr-w360dp-h760dp-xhdpi")
@Suppress("TooManyFunctions")
class ScreensTest {
    @get:Rule
    val rule = createComposeRule()

    private val loggedIn = AppState(phase = Phase.LoggedIn(Samples.mei()), status = Samples.status())
    private val shell = shellFor(loggedIn)
    private val menu = MenuState(Samples.menu())

    private fun shellFor(
        app: AppState,
        unfinished: List<PaymentView> = emptyList(),
    ) = Shell(
        light = lightOf(app),
        initial = app.user?.name?.take(1),
        urgent = urgentBanner(app),
        later = laterBanner(unfinished, false, null) { Samples.LABEL },
        simulator = app.simulator,
    )

    private fun shoot(
        name: String,
        language: AppLanguage = AppLanguage.FR,
        training: Boolean = false,
        content: @Composable () -> Unit,
    ) {
        val texts = ResourceTexts(ApplicationProvider.getApplicationContext(), language)
        rule.setContent {
            WaiterDensity(WIDTH_PX) {
                CompositionLocalProvider(LocalTexts provides texts, LocalLanguage provides language) {
                    PiliTheme(training = training) {
                        Box(Modifier.fillMaxSize().background(PiliTheme.colors.bgPrimary)) { content() }
                    }
                }
            }
        }
        rule.waitForIdle()
        rule.onRoot().captureRoboImage("src/test/screenshots/screens/$name.png")
    }

    private fun table(
        busy: TableBusy? = null,
        draft: DraftState? = DraftState.EDITING,
    ): TableState {
        val card = Samples.plan(draftCount = 3).tables.first { it.number == Samples.TABLE }
        val lines = if (draft == null) Samples.emptyDraft() else Samples.draft(draft)
        val order = if (draft == null) Samples.fullOrder() else Samples.sentOrder()
        val view = TableView(card.copy(busy = busy), order, lines, order.totalCents + lines.estimateCents, payment = null, stale = false)
        return TableState(Samples.TABLE, Samples.LABEL, view, touchedKey = "6")
    }

    private fun tables(
        name: String,
        app: AppState,
        stale: String? = null,
    ) = shoot(name, training = app.training) {
        val plan = PlanState(Samples.plan(draftCount = 3).copy(staleSince = stale))
        TablesScreen(shellFor(app, listOf(Samples.payment(PaymentStep.Unknown))), plan, null, {}, {}, {})
    }

    private fun order(
        name: String,
        table: TableState,
        desk: DeskState = DeskState(),
    ) = shoot(name) { OrderScreen(shell, OrderUi(table, menu, desk, true, false, Samples.status().provider), OrderActions()) }

    private fun payment(
        name: String,
        step: PaymentStep?,
        change: (PaymentState) -> PaymentState = { it },
    ) = shoot(name) {
        val request = ChargeRequest(Samples.TABLE, Samples.LABEL, Samples.ORDER, Samples.TOTAL, 7)
        PaymentScreen(shell, change(PaymentState(request, step?.let { Samples.payment(it) })), true, PaymentActions())
    }

    @Test
    fun p1Serial() = pairing("P1", PairingState(PairingStep.SERIAL, typed = true, serial = "VC23446L70128"))

    @Test
    fun p2Camera() = pairing("P2", PairingState(PairingStep.SCAN))

    @Test
    fun p3Refused() = pairing("P3", PairingState(PairingStep.REFUSED, error = Samples.error("pairing_invalid")))

    private fun pairing(
        name: String,
        state: PairingState,
    ) = shoot(name) { PairingScreen(Shell(), state, false, CameraAccess.DENIED, PairingActions()) {} }

    @Test
    fun l1Staff() =
        shoot("L1") {
            val login = LoginState(Samples.staff())
            StaffScreen(Shell(), Samples.TILL, login, true, LockReason.Idle(5), listOf(Samples.LABEL), AppLanguage.FR, {}, {})
        }

    @Test
    fun t3Offline() = tables("T3", loggedIn.copy(online = false), "2026-12-24T19:38:00+01:00")

    @Test
    fun t4Training() = tables("T4", loggedIn.copy(training = true))

    @Test
    fun t5PaymentToCheck() = tables("T5", loggedIn)

    @Test
    fun m1Chinese() = shoot("M1-zh", AppLanguage.ZH) { MenuScreen(shell, menu, table(), 4, MenuActions()) }

    @Test
    fun m2Search() = shoot("M2") { SearchScreen(shell, menu, Samples.draft(), "saumon", {}, {}, {}) }

    @Test
    fun m3Options() =
        shoot("M3") {
            MenuScreen(shell, menu, table(), 2, MenuActions())
            OptionsSheet(OptionPicks(menu.entries.getValue(200)).tapped(Samples.extras, 21), {}, {}, {})
        }

    @Test
    fun m4Note() =
        shoot("M4") {
            MenuScreen(shell, menu, table(), 4, MenuActions())
            NoteSheet(Samples.draft().lines.first(), Samples.menu().quickNotes, {}, {})
        }

    @Test
    fun o4OnTill() = order("O4", table(TableBusy.ON_TILL, null))

    @Test
    fun e1Sending() = order("E1", table(draft = DraftState.SENDING), DeskState(sending = true))

    @Test
    fun e3Unconfirmed() = order("E3", table(draft = DraftState.UNCONFIRMED))

    @Test
    fun e4NoSlip() = order("E4", table(draft = null), DeskState(slip = SlipState.NO_PRINTER))

    @Test
    fun c1Refusal() = payment("C1-error", null) { it.copy(error = Samples.error("payment_app_missing")) }

    @Test
    fun c4Reporting() = payment("C4", PaymentStep.Reporting(true))

    @Test
    fun c5Declined() =
        payment("C5", PaymentStep.Declined) {
            it.copy(view = it.view?.copy(message = Samples.error("payment_declined")))
        }

    @Test
    fun c6Unknown() = payment("C6", PaymentStep.Unknown) { it.copy(checkedAt = "19:44") }

    @Test
    fun c6Storage() = payment("C6-storage", PaymentStep.InPaymentApp) { it.copy(error = Samples.error("storage")) }

    @Test
    fun c7Recovering() = payment("C7", PaymentStep.NeedsRecovery)

    @Test
    fun c8Remaining() = payment("C8", PaymentStep.Remaining(780))

    @Test
    fun c9Waiting() = payment("C9", PaymentStep.WaitingForSale)

    @Test
    fun c10FinishAtTill() = payment("C10", PaymentStep.FinishAtTill)

    @Test
    fun k2NoPaper() =
        shoot("K2") {
            val ticket = TicketState("1", PrintKind.VAT_TICKET, Samples.LABEL, Samples.TOTAL, problem = Samples.error("print_no_paper"))
            TicketScreen(shell, ticket, {}, {})
        }

    @Test
    fun k3Unsure() = shoot("K3") { UnsureScreen(shell, Samples.job("1", PrintKind.VAT_TICKET, PrintState.UNSURE)) {} }

    @Test
    fun s1Account() =
        shoot("S1") {
            TablesScreen(shell, PlanState(Samples.plan(3)), null, {}, {}, {})
            val check = DeviceCheck(PrinterState.READY, true, "19:44")
            AccountSheet(Samples.mei(), loggedIn, check, 1, AppLanguage.FR, AccountActions())
        }

    @Test
    fun updateNeeded() = shoot("update") { UpdateScreen() }

    @Test
    fun storageBroken() = shoot("broken") { BrokenScreen(Samples.error("storage")) }

    private companion object {
        const val WIDTH_PX = 720
    }
}
