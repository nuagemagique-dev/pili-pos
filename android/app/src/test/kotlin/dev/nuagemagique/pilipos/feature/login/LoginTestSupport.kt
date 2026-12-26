@file:Suppress("MatchingDeclarationName")

package dev.nuagemagique.pilipos.feature.login

import android.content.Context
import dev.nuagemagique.pilipos.engine.DisposableEngine
import dev.nuagemagique.pilipos.engine.EngineFixture
import dev.nuagemagique.pilipos.engine.EngineGateway
import dev.nuagemagique.pilipos.engine.EngineHelpers
import dev.nuagemagique.pilipos.feature.checkout.CheckoutNatives
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.ErrorTexts
import dev.nuagemagique.pilipos.i18n.FdmTexts
import dev.nuagemagique.pilipos.i18n.MessageCatalog
import dev.nuagemagique.pilipos.nav.AppNavigator
import dev.nuagemagique.pilipos.ui.badge.BadgeRig
import dev.nuagemagique.pilipos.ui.badge.BadgeStore
import dev.nuagemagique.pilipos.ui.badge.badgeRigOver
import dev.nuagemagique.pilipos.ui.badge.badgeView
import dev.nuagemagique.pilipos.ui.badge.noBadges
import dev.nuagemagique.pilipos.ui.components.NumPadKey
import dev.nuagemagique.pilipos.ui.fdm.FdmStore
import dev.nuagemagique.pilipos.ui.feedback.ErrorPresenter
import dev.nuagemagique.pilipos.ui.feedback.ToastStore
import dev.nuagemagique.pilipos.ui.state.EftStore
import dev.nuagemagique.pilipos.ui.state.IntegrationsStore
import dev.nuagemagique.pilipos.ui.state.MemoryKeptParts
import dev.nuagemagique.pilipos.ui.state.OrderStore
import dev.nuagemagique.pilipos.ui.state.PosSettingsStore
import dev.nuagemagique.pilipos.ui.state.SessionStore
import dev.nuagemagique.pilipos.ui.state.WebshopOrdersStore
import io.mockk.coEvery
import java.io.File
import java.time.Clock
import java.time.Instant
import java.time.ZoneId
import java.time.ZoneOffset
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.setMain
import uniffi.pos_ffi.Backlog
import uniffi.pos_ffi.FdmHealth
import uniffi.pos_ffi.FdmSeverity
import uniffi.pos_ffi.Integrations
import uniffi.pos_ffi.MailStatus
import uniffi.pos_ffi.OnlineOrdersStatus
import uniffi.pos_ffi.OpenShift
import uniffi.pos_ffi.PaymentTerminalStatus
import uniffi.pos_ffi.PiliApiHealth
import uniffi.pos_ffi.PosSettings
import uniffi.pos_ffi.User
import uniffi.pos_ffi.UserRole

internal const val ADMIN_INSZ = "85010100123"
internal const val CASHIER_INSZ = "90020200234"
internal const val WAITER_INSZ = "95030300345"

@Suppress("LongParameterList")
internal fun user(
    insz: String,
    name: String,
    role: UserRole,
    hasPin: Boolean = true,
    active: Boolean = true,
    presenceOnly: Boolean = false,
): User = User(insz = insz, name = name, role = role, active = active, hasPin = hasPin, presenceOnly = presenceOnly)

internal val admin = user(ADMIN_INSZ, "Alice", UserRole.ADMIN)
internal val cashier = user(CASHIER_INSZ, "Bob", UserRole.CASHIER)
internal val waiterNoPin = user(WAITER_INSZ, "Chen", UserRole.WAITER, hasPin = false)

internal fun settings(
    training: Boolean = false,
    restaurant: String = "Chez Pili",
    terminal: String = "T1",
    version: String = "pili-pos-android/1.2.3",
    printer: String? = "192.168.1.50:9100",
): PosSettings =
    PosSettings(
        trainingMode = training,
        printerAddress = printer,
        fdmUrl = "http://fdm",
        posId = "POS1",
        terminalId = terminal,
        restaurantName = restaurant,
        language = "fr",
        configProblems = emptyList(),
        posSwVersion = version,
    )

internal fun fdmHealth(severity: FdmSeverity): FdmHealth =
    FdmHealth(
        connected = severity != FdmSeverity.BLOCKING,
        answered = true,
        severity = severity,
        code = null,
        mandatory = false,
        checkedAt = "2026-10-09T10:00:00Z",
        nextCheckAt = null,
    )

/** The online orders link: [linked] is set up with the last pull fine, else not set up. */
internal fun hubriseInfo(linked: Boolean): OnlineOrdersStatus =
    OnlineOrdersStatus(
        configured = linked,
        authError = false,
        sync = PiliApiHealth(0L, null, null, null, null, null, null),
        outbox = Backlog(0L, 0L),
        outboxError = null,
        failedOrders = 0L,
        staleOrders = 0L,
    )

internal fun hubriseSwitch(enabled: Boolean): Integrations =
    Integrations(
        hubriseEnabled = enabled,
        onlineOrdersOpen = 0L,
        hubriseLog = emptyList(),
    )

internal fun mailStatus(
    configured: Boolean,
    reachable: Boolean,
): MailStatus = MailStatus(configured = configured, reachable = reachable, allowDigitalOnly = false)

internal fun terminalStatus(
    configured: Boolean = true,
    connected: Boolean = true,
    busy: Boolean = false,
    detail: String? = null,
): PaymentTerminalStatus =
    PaymentTerminalStatus(
        configured = configured,
        kind = if (configured) "ccv_opi" else null,
        connected = connected,
        busy = busy,
        detail = detail,
    )

internal fun shift(
    insz: String,
    startedAt: String = "2026-10-09 09:05:00",
): OpenShift = OpenShift(userInsz = insz, startedAt = startedAt)

/** Stubs every read the login screen makes on [engine]; a test overrides the one it cares about afterwards. */
internal fun stubReads(
    engine: DisposableEngine,
    users: List<User> = listOf(admin, cashier, waiterNoPin),
    shifts: List<OpenShift> = emptyList(),
    hubrise: Boolean = false,
) {
    coEvery { engine.listUsers() } returns users
    coEvery { engine.listOpenShifts() } returns shifts
    coEvery { engine.checkPrinter() } returns true
    coEvery { engine.checkKitchenPrinter() } returns null
    coEvery { engine.checkMailStatus() } returns mailStatus(configured = false, reachable = false)
    coEvery { engine.checkPaymentTerminal() } returns terminalStatus(configured = false, connected = false)
    coEvery { engine.onlineOrdersStatus() } returns hubriseInfo(true)
    coEvery { engine.fdmHealth() } returns null
    coEvery { engine.fdmCheckNow() } returns fdmHealth(FdmSeverity.INFO)
    coEvery { engine.getSettings() } returns settings()
    coEvery { engine.getIntegrations() } returns hubriseSwitch(hubrise)
    coEvery { engine.getBadgeSettings() } returns badgeView()
    coEvery { engine.listBadges() } returns noBadges()
}

/** The login entry point over the given real stores. */
@Suppress("LongParameterList")
internal class TestEntryPoint(
    private val session: SessionStore,
    private val settings: PosSettingsStore,
    private val integrations: IntegrationsStore,
    private val fdm: FdmStore,
    private val gateway: EngineGateway,
    private val errors: ErrorPresenter,
    private val toasts: ToastStore,
    private val catalog: MessageCatalog,
    private val errorTexts: ErrorTexts,
    private val badges: BadgeStore,
    private val order: OrderStore,
    private val webshop: WebshopOrdersStore,
) : LoginEntryPoint {
    override fun session(): SessionStore = session

    override fun settings(): PosSettingsStore = settings

    override fun integrations(): IntegrationsStore = integrations

    override fun fdm(): FdmStore = fdm

    override fun gateway(): EngineGateway = gateway

    override fun errors(): ErrorPresenter = errors

    override fun toasts(): ToastStore = toasts

    override fun catalog(): MessageCatalog = catalog

    override fun errorTexts(): ErrorTexts = errorTexts

    override fun badges(): BadgeStore = badges

    override fun order(): OrderStore = order

    override fun webshop(): WebshopOrdersStore = webshop
}

/** An [AppNavigator] that records what it was asked. */
internal class RecordingNavigator : AppNavigator {
    val calls: MutableList<String> = mutableListOf()

    override fun navigate(route: String) {
        calls += "navigate:$route"
    }

    override fun back() {
        calls += "back"
    }

    override fun toLogin() {
        calls += "toLogin"
    }

    override fun replaceAll(route: String) {
        calls += "replaceAll:$route"
    }
}

/** A started login view model with the real stores it drives, built on one engine fixture. */
@Suppress("LongParameterList")
internal class LoginRig(
    val f: EngineFixture,
    val model: LoginViewModel,
    val toasts: ToastStore,
    val settings: PosSettingsStore,
    val catalog: MessageCatalog,
    val badges: BadgeRig,
    val session: SessionStore,
    val order: OrderStore,
) {
    val state get() = model.state.value

    /** The French text of Vue [key]. */
    fun text(
        key: String,
        vars: Map<String, Any> = emptyMap(),
    ): String = catalog.text(key, AppLanguage.FR, vars)

    fun lastToast() = toasts.toasts.value.last()

    /** Presses the digits on the PIN pad. */
    fun type(digits: String) {
        digits.forEach { model.onPinKey(NumPadKey.Digit(it)) }
    }

    /** Presses the digits on the INSZ numpad. */
    fun typeInsz(digits: String) {
        digits.forEach { model.onInszKey(NumPadKey.Digit(it)) }
    }
}

/** An engine fixture under [root] whose reads are stubbed; the main dispatcher is the fixture's. */
@OptIn(ExperimentalCoroutinesApi::class)
internal fun TestScope.loginFixture(root: File): EngineFixture {
    val f = EngineFixture(this, root)
    Dispatchers.setMain(f.dispatcher)
    stubReads(f.engine)
    return f
}

/** Builds the view model over real stores on [f]; the engine is opened first unless [open] is false. */
@OptIn(ExperimentalCoroutinesApi::class)
internal suspend fun TestScope.startLogin(
    f: EngineFixture,
    context: Context,
    open: Boolean = true,
): LoginRig {
    val gateway = f.gateway(this)
    val toasts = ToastStore(backgroundScope)
    val catalog = MessageCatalog(context)
    val errorTexts = ErrorTexts(catalog, FdmTexts(catalog))
    val errors = ErrorPresenter(toasts, errorTexts)
    val session = SessionStore(gateway, f.events, backgroundScope)
    val settings = PosSettingsStore(context, gateway, f.events, backgroundScope)
    val integrations = IntegrationsStore(gateway, f.events, backgroundScope)
    val fdm = FdmStore(gateway, f.events, errors, toasts, FdmTexts(catalog), settings, backgroundScope)
    if (open) {
        f.holder.open()
        runCurrent()
    }
    val badges = badgeRigOver(f, gateway, session, toasts, errors, settings, catalog)
    val order = OrderStore(gateway, f.events, backgroundScope, MemoryKeptParts())
    val webshop =
        WebshopOrdersStore(
            gateway,
            f.events,
            errors,
            toasts,
            integrations,
            settings,
            catalog,
            EftStore(gateway, errors, settings, backgroundScope),
            EngineHelpers(CheckoutNatives(), UnconfinedTestDispatcher(testScheduler)),
            backgroundScope,
        )
    val entry =
        TestEntryPoint(session, settings, integrations, fdm, gateway, errors, toasts, catalog, errorTexts, badges.store, order, webshop)
    val model = LoginViewModel(entry, clock = virtualClock())
    runCurrent()
    return LoginRig(f, model, toasts, settings, catalog, badges, session, order)
}

/** A clock that follows the virtual time of the test. */
@OptIn(ExperimentalCoroutinesApi::class)
private fun TestScope.virtualClock(): Clock {
    val start = Instant.parse("2026-12-24T12:00:00Z")
    return object : Clock() {
        override fun getZone(): ZoneId = ZoneOffset.UTC

        override fun withZone(zone: ZoneId?): Clock = this

        override fun instant(): Instant = start.plusMillis(testScheduler.currentTime)
    }
}
