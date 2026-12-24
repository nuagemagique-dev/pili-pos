package dev.nuagemagique.pilipos.waiter

import dev.nuagemagique.pilipos.waiter.core.AppLaunch
import dev.nuagemagique.pilipos.waiter.core.ClientEvent
import dev.nuagemagique.pilipos.waiter.core.HandheldClientInterface
import dev.nuagemagique.pilipos.waiter.core.Provider
import dev.nuagemagique.pilipos.waiter.data.AppStore
import dev.nuagemagique.pilipos.waiter.data.ClientOpener
import dev.nuagemagique.pilipos.waiter.data.PlanStore
import dev.nuagemagique.pilipos.waiter.nav.Navigator
import dev.nuagemagique.pilipos.waiter.payment.PaymentApps
import dev.nuagemagique.pilipos.waiter.payment.PaymentController
import dev.nuagemagique.pilipos.waiter.payment.PaymentHost
import dev.nuagemagique.pilipos.waiter.payment.PaymentLauncher
import dev.nuagemagique.pilipos.waiter.printer.PrintOutcome
import dev.nuagemagique.pilipos.waiter.printer.PrinterState
import dev.nuagemagique.pilipos.waiter.printer.ReceiptPrinter
import dev.nuagemagique.pilipos.waiter.printer.TicketDesk
import dev.nuagemagique.pilipos.waiter.ui.feedback.Feedback
import dev.nuagemagique.pilipos.waiter.ui.feedback.ToastStore
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.test.TestCoroutineScheduler
import kotlinx.coroutines.test.UnconfinedTestDispatcher

/** A client that is already there. */
class FakeOpener(
    private val client: HandheldClientInterface,
    override val serial: String? = "VC23446L70128",
) : ClientOpener {
    override fun open(): HandheldClientInterface = client
}

class FakePrinter : ReceiptPrinter {
    var state = PrinterState.READY
    var outcome = PrintOutcome.PRINTED
    val papers = mutableListOf<ByteArray>()

    override suspend fun state(): PrinterState = state

    override suspend fun print(bytes: ByteArray): PrintOutcome = outcome.also { if (it != PrintOutcome.NOTHING_SENT) papers += bytes }
}

object SilentFeedback : Feedback {
    override fun added() = Unit

    override fun result() = Unit
}

/** An activity: it notes what it opens. */
class FakeHost : PaymentHost {
    val opened = mutableListOf<AppLaunch>()
    var finds = true

    override fun open(launch: AppLaunch): Boolean = finds.also { if (it) opened += launch }
}

/** One process of the app without a screen: the real stores over [client], which outlives it like the disk does. */
@OptIn(ExperimentalCoroutinesApi::class)
class Rig(
    val client: FakeClient = FakeClient(),
    installed: Boolean = true,
    val printer: FakePrinter = FakePrinter(),
    /** What the app talks to, when it is not [client] itself. */
    opened: HandheldClientInterface = client,
) {
    private val scheduler = TestCoroutineScheduler()
    val dispatcher = UnconfinedTestDispatcher(scheduler)
    private val scope = CoroutineScope(SupervisorJob() + dispatcher)

    val store = AppStore(FakeOpener(opened), scope, dispatcher)
    val plan = PlanStore(store, scope)
    val toasts = ToastStore(scope)
    val tickets = TicketDesk(store, printer, toasts, scope)
    val navigator = Navigator()
    val launcher = PaymentLauncher(scope)
    private val apps =
        object : PaymentApps {
            override fun isInstalled(provider: Provider) = installed
        }
    val payments = PaymentController(store, plan, apps, tickets, navigator, SilentFeedback, launcher, scope)
    val start = AppStart(store, tickets, payments, scope)
    val host = FakeHost()

    /** The app opens with its activity in front. */
    fun begin() =
        apply {
            start.once()
            launcher.resumed(host)
            settle()
        }

    fun settle() = scheduler.runCurrent()

    fun after(ms: Long) {
        scheduler.advanceTimeBy(ms)
        scheduler.runCurrent()
    }

    fun event(event: ClientEvent) {
        client.events.trySend(event)
        settle()
    }

    /** The payment app covers the activity, answers [extras], and the activity comes back. */
    fun answer(extras: Map<String, String>?) {
        launcher.paused(host)
        launcher.answer(extras)
        launcher.resumed(host)
        settle()
    }
}
