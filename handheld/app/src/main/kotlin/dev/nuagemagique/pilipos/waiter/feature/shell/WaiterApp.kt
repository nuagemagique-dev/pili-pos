package dev.nuagemagique.pilipos.waiter.feature.shell

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.hilt.navigation.compose.hiltViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.nuagemagique.pilipos.waiter.core.Phase
import dev.nuagemagique.pilipos.waiter.data.AppState
import dev.nuagemagique.pilipos.waiter.feature.login.LoginRoute
import dev.nuagemagique.pilipos.waiter.feature.login.initialOf
import dev.nuagemagique.pilipos.waiter.feature.menu.MenuRoute
import dev.nuagemagique.pilipos.waiter.feature.order.OrderRoute
import dev.nuagemagique.pilipos.waiter.feature.pairing.PairingRoute
import dev.nuagemagique.pilipos.waiter.feature.payment.PaymentActions
import dev.nuagemagique.pilipos.waiter.feature.payment.PaymentScreen
import dev.nuagemagique.pilipos.waiter.feature.tables.TablesScreen
import dev.nuagemagique.pilipos.waiter.feature.ticket.TicketScreen
import dev.nuagemagique.pilipos.waiter.feature.ticket.UnsureScreen
import dev.nuagemagique.pilipos.waiter.i18n.LocalLanguage
import dev.nuagemagique.pilipos.waiter.i18n.LocalTexts
import dev.nuagemagique.pilipos.waiter.i18n.ResourceTexts
import dev.nuagemagique.pilipos.waiter.nav.Place
import dev.nuagemagique.pilipos.waiter.payment.PaymentFrame
import dev.nuagemagique.pilipos.waiter.ui.components.BackPress
import dev.nuagemagique.pilipos.waiter.ui.components.GuardInput
import dev.nuagemagique.pilipos.waiter.ui.components.InputGuard
import dev.nuagemagique.pilipos.waiter.ui.components.LocalInputGuard
import dev.nuagemagique.pilipos.waiter.ui.components.Shell
import dev.nuagemagique.pilipos.waiter.ui.components.ToastOverlay
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme
import dev.nuagemagique.pilipos.waiter.ui.theme.WaiterDensity

/** The app: language, scale and colours, then the screen that comes first (UX section 2, "At start"). */
@Composable
fun WaiterApp(vm: RootViewModel = hiltViewModel()) {
    val language by vm.preferences.language.collectAsStateWithLifecycle()
    val root by vm.root.collectAsStateWithLifecycle()
    val toast by vm.toasts.toast.collectAsStateWithLifecycle()
    val context = LocalContext.current
    val texts = remember(context, language) { ResourceTexts(context, language) }
    val guard = remember { InputGuard() }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        WaiterDensity(constraints.maxWidth) {
            CompositionLocalProvider(LocalTexts provides texts, LocalLanguage provides language, LocalInputGuard provides guard) {
                PiliTheme(training = root.app.training) {
                    Box(Modifier.fillMaxSize()) {
                        GuardInput(screenKey(root))
                        Root(vm, root)
                        ToastOverlay(toast, vm.toasts::dismiss)
                    }
                }
            }
        }
    }
}

/** What makes another screen for the finger: the buttons may have moved under it. */
private fun screenKey(root: RootState): Any =
    listOf(root.app.phase, root.place, root.payment?.frame, root.ticket?.problem == null, root.ticket?.printed, root.unsure?.id)

@Suppress("CyclomaticComplexMethod") // One line per screen, the most pressing first.
@Composable
private fun Root(
    vm: RootViewModel,
    root: RootState,
) {
    var account by rememberSaveable { mutableStateOf(false) }
    val around by vm.around.collectAsStateWithLifecycle()
    val app = root.app
    val shell = shellOf(app, around, vm) { account = true }
    val broken = app.broken
    val unsure = root.unsure
    val payment = root.payment?.takeIf { it.frame != PaymentFrame.DONE }
    val ticket = root.ticket
    when {
        broken != null -> BrokenScreen(broken)
        app.phase == null -> OpeningScreen()
        // A payment that waits for an answer goes on even when the till wants a newer version.
        app.updateNeeded && payment == null -> UpdateScreen()
        unsure != null -> UnsureScreen(shell, unsure, vm.ticketActions::answer)
        payment != null -> {
            val desk = vm.paymentActions
            PaymentScreen(shell, payment, app.user != null, remember(desk) { actionsOf(vm) })
        }
        ticket != null -> TicketScreen(shell, ticket, vm.ticketActions::printAgain, vm.ticketActions::leave)
        app.phase is Phase.Unpaired -> PairingRoute(shell, app.removed)
        app.phase is Phase.LoggedOut -> LoginRoute(shell, app, vm.tablesWithDraft())
        else -> Service(vm, root.place, shell)
    }
    val service = payment == null && ticket == null && unsure == null
    if (app.user == null) account = false
    if (account && service) {
        AccountRoute(vm, app, around.unfinished.size) { account = false }
    }
}

private fun actionsOf(vm: RootViewModel): PaymentActions =
    with(vm.paymentActions) { PaymentActions(onCharge = ::charge, onRetry = ::retry, onCheck = ::check, onClose = ::close) }

/** The three places of the service. */
@Composable
private fun Service(
    vm: RootViewModel,
    place: Place,
    shell: Shell,
) {
    when (place) {
        Place.Tables -> {
            val plan by vm.tables.collectAsStateWithLifecycle()
            var zone by rememberSaveable { mutableStateOf<String?>(null) }
            LaunchedEffect(Unit) { vm.reloadTables() }
            TablesScreen(shell, plan, zone, { zone = it }, vm::openTable, vm::reloadTables)
        }
        is Place.Order -> {
            BackPress { vm.go(Place.Tables) }
            OrderRoute(shell, place.table, vm::go)
        }
        is Place.Menu -> MenuRoute(shell, place.table, vm::go)
    }
}

private fun shellOf(
    app: AppState,
    around: Around,
    vm: RootViewModel,
    onAccount: () -> Unit,
): Shell =
    Shell(
        light = lightOf(app),
        initial = app.user?.name?.let(::initialOf),
        urgent = urgentBanner(app),
        later =
            if (app.user == null) null else laterBanner(around.unfinished, around.ticketWaiting, around.idleSeconds, vm::labelOf),
        simulator = app.simulator,
        onAccount = onAccount,
        onBanner = vm::onBanner,
    )
