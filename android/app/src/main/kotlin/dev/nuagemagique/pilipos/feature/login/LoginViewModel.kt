package dev.nuagemagique.pilipos.feature.login

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.ui.badge.PinRequest
import dev.nuagemagique.pilipos.ui.badge.READER_OFF
import dev.nuagemagique.pilipos.ui.components.NumPadKey
import dev.nuagemagique.pilipos.ui.components.PinMode
import dev.nuagemagique.pilipos.ui.components.PinPadState
import dev.nuagemagique.pilipos.ui.feedback.DEFAULT_TOAST_TTL_MS
import dev.nuagemagique.pilipos.ui.feedback.ToastVariant
import dev.nuagemagique.pilipos.ui.scaffold.PRINTER_POLL_MS
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import uniffi.pos_ffi.BadgeSettingsView
import uniffi.pos_ffi.OrderStatus
import uniffi.pos_ffi.PosException
import uniffi.pos_ffi.PosSettings
import uniffi.pos_ffi.User
import uniffi.pos_ffi.UserRole
import java.time.Clock
import java.time.Duration
import java.time.Instant
import java.util.concurrent.atomic.AtomicBoolean

/** Lifetime of the toast that warns about an operator without a PIN, in milliseconds (5000 in `LoginView.vue`). */
private const val NO_PIN_TOAST_MS: Long = 5000L

/** Lifetime of the toast that reports a failed clock-out, in milliseconds (6000 in `auth.ts`). */
private const val PRESENCE_TOAST_MS: Long = 6000L

/** The engine code of a manager who has no PIN yet. */
private const val PIN_SETUP_REQUIRED = "pin_setup_required"

/** The engine code of an INSZ typed by hand whose operator has a PIN. */
private const val PIN_REQUIRED = "pin_required"

/**
 * State holder of the login screen, a port of the script of `ui/src/views/LoginView.vue`.
 *
 * The engine owns every rule (clock-in, PIN checks, end of shift): this only calls it through the shared stores
 * and the gateway and keeps what the screen shows. Every engine failure is caught: with the engine not ready
 * the screen shows the INSZ entry and the checks as not configured.
 *
 * It never navigates by itself. The only effect, [LoginEffect.GoToTables], is sent after an action of the
 * operator succeeded (PD204, PD205, PD211).
 */
@Suppress("TooManyFunctions") // One entry per action of the screen, as the script of LoginView.vue.
internal class LoginViewModel(
    private val entry: LoginEntryPoint,
    fdm: FdmProbe = StoreFdmProbe(entry.fdm()),
    private val clock: Clock = Clock.systemUTC(),
) : ViewModel() {
    private val settings = entry.settings()
    private val badges = entry.badges()
    private val checks = LoginStartupChecks(entry.gateway(), fdm)
    private val own = MutableStateFlow(LoginUiState())
    private val effectChannel = Channel<LoginEffect>(Channel.BUFFERED)

    /** One run at a time: a slow device (the card terminal waits for its answer) is never probed twice at once. */
    private val checking = AtomicBoolean(false)
    private var lastChecksAt: Instant? = null

    /** What the screen draws. */
    val state: StateFlow<LoginUiState> =
        combine(
            own,
            settings.settings,
            settings.trainingMode,
            badges.settings,
        ) { base, engine, training, reader ->
            withSettings(base, engine, training, reader)
        }.stateIn(
            viewModelScope,
            SharingStarted.Eagerly,
            withSettings(
                own.value,
                settings.settings.value,
                settings.trainingMode.value,
                badges.settings.value,
            ),
        )

    /** One-shot effects, each delivered once. */
    val effects: Flow<LoginEffect> = effectChannel.receiveAsFlow()

    init {
        viewModelScope.launch(start = CoroutineStart.UNDISPATCHED) {
            entry.session().idleLockedAfterMin.collect { minutes -> own.update { it.copy(idleLockedAfterMin = minutes) } }
        }
        viewModelScope.launch(start = CoroutineStart.UNDISPATCHED) {
            entry.session().staffSwitch.collect { option ->
                own.update { it.copy(staffSwitch = option.enabled, ready = option.ready.toSet()) }
            }
        }
        viewModelScope.launch { runChecks() }
        viewModelScope.launch { loadShifts() }
        viewModelScope.launch { loadUsers() }
        observeBadges()
    }

    override fun onCleared() {
        badges.setEndShiftMode(false)
    }

    // ── Badge reader (lane 5) ─────────────────────────────────────

    /**
     * What the badge store says to this screen: a manager's badge opens their PIN pad (never a session, L5-D6), a
     * cashier's badge already opened the session (the same way out as a PIN login), the end-of-shift mode of the
     * PIN pad is told to the store (a scan then clocks its holder out), and a registered arrival or departure
     * refreshes the tiles (and closes an open end-of-shift pad, whose job a badge has done).
     */
    private fun observeBadges() {
        viewModelScope.launch(start = CoroutineStart.UNDISPATCHED) { badges.pinRequests.collect { openPinFor(it) } }
        viewModelScope.launch(start = CoroutineStart.UNDISPATCHED) {
            badges.loggedIn.collect {
                own.update { current -> current.copy(pin = null, firstPin = null) }
                afterLogin()
            }
        }
        viewModelScope.launch(start = CoroutineStart.UNDISPATCHED) {
            own.map { it.pin?.endShift == true }.distinctUntilChanged().collect { badges.setEndShiftMode(it) }
        }
        viewModelScope.launch(start = CoroutineStart.UNDISPATCHED) {
            badges.presenceVersion.drop(1).collect {
                if (own.value.pin?.endShift == true) cancelPin()
                loadShifts()
            }
        }
    }

    private fun openPinFor(request: PinRequest) {
        own.update { it.copy(error = null, numpadMode = false) }
        val known = own.value.users.firstOrNull { it.insz == request.insz }
        if (known != null) {
            onTile(known)
        } else {
            openPin(User(insz = request.insz, name = request.name, role = UserRole.ADMIN, active = true, hasPin = true))
        }
    }

    // ── Start-up loading ──────────────────────────────────────────

    private suspend fun runChecks() {
        if (!checking.compareAndSet(false, true)) return
        try {
            // The HubRise switch loads when the engine turns ready: make sure it has before reading it.
            if (entry.integrations().state.value == null) entry.integrations().load()
            val list = checks.run(entry.integrations().hubriseEnabled.value)
            val now = clock.instant()
            lastChecksAt = now
            own.update { it.copy(checks = list, checkedAt = list.associate { c -> c.id to now }, fdmCode = checks.fdmCode) }
        } finally {
            checking.set(false)
        }
    }

    /** Milliseconds since the last full check, at most [PRINTER_POLL_MS]; 0 while none ended yet (one is running). */
    private fun sinceLastChecks(): Long =
        lastChecksAt?.let { Duration.between(it, clock.instant()).toMillis().coerceIn(0, PRINTER_POLL_MS) } ?: 0

    // ── Status sheet (UX audit L2) ────────────────────────────────

    /** A tap on a check row: opens the status sheet of that device. */
    fun openDevice(id: CheckId) {
        own.update { it.copy(deviceSheet = id) }
    }

    /** Closes the status sheet. */
    fun closeDevice() {
        own.update { it.copy(deviceSheet = null) }
    }

    /** "Réessayer maintenant" of the status sheet: runs the check of that device again, that one only. */
    fun retryDevice() {
        val id = own.value.deviceSheet ?: return
        if (own.value.deviceBusy) return
        viewModelScope.launch {
            own.update { it.copy(deviceBusy = true) }
            try {
                val fresh = checks.runOne(id, entry.integrations().hubriseEnabled.value)
                val now = clock.instant()
                own.update { current ->
                    current.copy(
                        checks = current.checks.map { if (it.id == id && fresh != null) fresh else it },
                        checkedAt = current.checkedAt + (id to now),
                        fdmCode = if (id == CheckId.Fdm) checks.fdmCode else current.fdmCode,
                    )
                }
            } finally {
                own.update { it.copy(deviceBusy = false) }
            }
        }
    }

    /**
     * Checks the devices again every [PRINTER_POLL_MS] until cancelled, as the header lights are: a device that drops
     * while the login screen stays open must not stay green. The first check ran when the screen opened. The screen
     * runs this only while it is shown: back after a longer time, the devices are checked at once.
     */
    suspend fun pollChecks() {
        delay(PRINTER_POLL_MS - sinceLastChecks())
        while (true) {
            runChecks()
            delay(PRINTER_POLL_MS)
        }
    }

    private suspend fun loadShifts() {
        val shifts = attempt { entry.gateway().call { engine -> engine.listOpenShifts() } }.getOrDefault(emptyList())
        own.update { it.copy(shifts = shifts, shiftsLoaded = true) }
        entry.session().loadStaffSwitch()
    }

    private suspend fun loadUsers() {
        attempt { entry.gateway().call { engine -> engine.listUsers() } }.fold(
            onSuccess = { list ->
                // Presence-only staff (kitchen) never log in: no tile for them.
                val active = list.filter { it.active && !it.presenceOnly }
                own.update { it.copy(users = active, numpadMode = active.isEmpty()) }
            },
            onFailure = { own.update { it.copy(numpadMode = true) } },
        )
    }

    // ── After a login ─────────────────────────────────────────────

    /**
     * Where a successful login goes: Tables, except for the order the same operator left through an idle lock, which
     * opens again (UX audit T6, `goAfterLogin` of `postLogin.ts`) when it is still open. Another operator, an order
     * closed or voided meanwhile, or none, lands on Tables. Any login forgets what the lock remembered.
     */
    private suspend fun afterLogin() {
        val lockedUser = entry.session().takeIdleLockedUser()
        val lockedOrder = entry.order().takeLockedOrderId()
        val me = entry.session().currentUser.value?.insz
        if (me != null && me == lockedUser && lockedOrder != null) {
            val open =
                attempt { entry.gateway().call { engine -> engine.getOrder(lockedOrder) } }
                    .getOrNull()
                    ?.let { it.status == OrderStatus.OPEN } == true
            if (open) {
                effectChannel.send(LoginEffect.GoToOrder(lockedOrder))
                return
            }
        }
        effectChannel.send(LoginEffect.GoToTables)
    }

    // ── Tiles and the PIN panel ───────────────────────────────────

    /** A tap on the tile of [user] (`quickLogin`). */
    fun onTile(user: User) {
        own.update { it.copy(error = null) }
        val shown = own.value
        when {
            shown.endShiftPick && shown.shiftStart(user.insz) != null ->
                own.update { it.copy(pin = PinPanel(user, endShift = true)) }
            shown.tapLogsIn(user) -> loginByTap(user)
            user.hasPin -> openPin(user)
            user.role == UserRole.ADMIN -> askFirstPin(user.insz, user.name)
            own.value.shiftStart(user.insz) != null -> openPin(user)
            else -> loginWithoutPin(user)
        }
    }

    /** Someone on shift whose name is enough; when the engine wants the PIN after all, their pad opens. */
    private fun loginByTap(user: User) {
        viewModelScope.launch {
            attempt { entry.session().login(user.insz, null) }.fold(
                onSuccess = { afterLogin() },
                onFailure = { failure ->
                    if (codeOf(failure) == PIN_REQUIRED) openPin(user) else own.update { it.copy(error = describeError(failure)) }
                },
            )
        }
    }

    /** "Terminer un service" under the tiles, and back: the next tile tapped ends that shift with its PIN. */
    fun toggleEndShiftPick() {
        own.update { it.copy(endShiftPick = !it.endShiftPick, pin = null, error = null) }
    }

    private fun openPin(user: User) {
        own.update { it.copy(pin = PinPanel(user)) }
    }

    /** A key of the PIN pad; the 4th digit logs in, or ends the shift in end-shift mode. */
    fun onPinKey(key: NumPadKey) {
        val panel = own.value.pin ?: return
        val pin = panel.pad.apply(key) ?: return
        viewModelScope.launch { submitPin(panel, pin) }
    }

    private suspend fun submitPin(
        panel: PinPanel,
        pin: String,
    ) {
        if (panel.endShift) {
            finishShift(panel, pin)
            return
        }
        attempt { entry.session().login(panel.user.insz, pin) }.fold(
            onSuccess = {
                panel.pad.succeeded()
                own.update { it.copy(pin = null) }
                afterLogin()
            },
            onFailure = { showPanelFailure(panel, describeError(it)) },
        )
    }

    /** Clocks the operator out (S event) and stays on the login screen, then reloads the open shifts. */
    private suspend fun finishShift(
        panel: PinPanel,
        pin: String?,
    ) {
        val user = panel.user
        attempt { entry.session().endShift(user.insz, pin) }.fold(
            onSuccess = { result ->
                if (result.success) {
                    toast(ToastVariant.Success, text("shift_ended", "name" to user.name))
                } else {
                    val reason = entry.errors().textRaw(result.error ?: "FDM error", language(), text("presence_failed"))
                    entry.toasts().show(reason, ToastVariant.Error, PRESENCE_TOAST_MS)
                }
                own.update { it.copy(pin = null, endShiftPick = false) }
                loadShifts()
            },
            onFailure = { showPanelFailure(panel, describeError(it)) },
        )
    }

    /** The pad of an operator with a PIN shows the refusal and clears itself; the panel of one without shows it alone. */
    private fun showPanelFailure(
        panel: PinPanel,
        message: String,
    ) {
        if (panel.user.hasPin) {
            panel.pad.failed(message)
        } else {
            own.update { current -> current.copy(pin = current.pin?.copy(error = message)) }
        }
    }

    /** The back button of the PIN panel (`cancelPin`). */
    fun cancelPin() {
        own.update { it.copy(pin = null) }
    }

    /** The end-shift button of the PIN panel: the PIN now ends the shift instead of logging in, and back. */
    fun toggleEndShift() {
        setEndShiftMode(own.value.pin?.endShift != true)
    }

    /**
     * The two buttons of an operator on shift (UX audit L1): "Se connecter" (the PIN logs in) and "Terminer le service"
     * (the PIN ends the shift). Choosing the one already chosen changes nothing.
     */
    fun setEndShiftMode(end: Boolean) {
        own.update { current ->
            val panel = current.pin ?: return@update current
            if (panel.endShift == end) return@update current
            current.copy(pin = panel.copy(endShift = end, pad = PinPadState(PinMode.Verify), error = null))
        }
    }

    /** The login button of the panel of an operator on shift without a PIN. */
    fun loginFromPanel() {
        val panel = own.value.pin ?: return
        loginWithoutPin(panel.user)
    }

    /** The end-shift button of the panel of an operator on shift without a PIN: no PIN to ask. */
    fun endShiftFromPanel() {
        val panel = own.value.pin ?: return
        viewModelScope.launch { finishShift(panel, null) }
    }

    private fun loginWithoutPin(user: User) {
        viewModelScope.launch {
            attempt { entry.session().login(user.insz, null) }.fold(
                onSuccess = {
                    toast(ToastVariant.Warning, text("pin_not_set_warning"), NO_PIN_TOAST_MS)
                    afterLogin()
                },
                onFailure = { failure ->
                    if (codeOf(failure) == PIN_SETUP_REQUIRED) {
                        askFirstPin(user.insz, user.name)
                    } else {
                        own.update { it.copy(error = describeError(failure)) }
                    }
                },
            )
        }
    }

    // ── INSZ entry ────────────────────────────────────────────────

    /** The button under the tiles: swaps the people on shift and the list of the others. */
    fun togglePickList() {
        own.update { it.copy(pickList = !it.pickList, pin = null, error = null, endShiftPick = false) }
    }

    /** The "other person" / back button of the list: swaps the tiles and the INSZ entry (`toggleInsz`). */
    fun toggleInsz() {
        own.update { it.copy(numpadMode = !it.numpadMode, insz = "", pin = null) }
    }

    /** A key of the INSZ numpad. */
    fun onInszKey(key: NumPadKey) {
        own.update { current ->
            val typed = current.insz
            val next =
                when (key) {
                    NumPadKey.Clear -> ""
                    NumPadKey.Backspace -> typed.dropLast(1)
                    is NumPadKey.Digit -> if (typed.length < LoginUiState.INSZ_LENGTH) typed + key.digit else typed
                }
            current.copy(insz = next)
        }
    }

    /** The login button of the INSZ entry; the operator who needs a PIN gets the PIN panel. */
    fun submitInsz() {
        val insz = own.value.insz
        if (insz.length != LoginUiState.INSZ_LENGTH) {
            own.update { it.copy(error = text("settings_err_11_digits_required")) }
            return
        }
        own.update { it.copy(error = null) }
        viewModelScope.launch {
            attempt { entry.session().login(insz, null) }.fold(
                onSuccess = { afterLogin() },
                onFailure = { onInszRefused(insz, it) },
            )
        }
    }

    private fun onInszRefused(
        insz: String,
        failure: Throwable,
    ) {
        when (codeOf(failure)) {
            PIN_SETUP_REQUIRED -> askFirstPin(insz, own.value.nameOf(insz))
            PIN_REQUIRED -> {
                val known = own.value.users.firstOrNull { it.insz == insz }
                openPin(known ?: User(insz = insz, name = insz, role = UserRole.WAITER, active = true, hasPin = true))
            }
            else -> own.update { it.copy(error = describeError(failure)) }
        }
    }

    // ── First PIN ─────────────────────────────────────────────────

    private fun askFirstPin(
        insz: String,
        name: String,
    ) {
        own.update { it.copy(firstPin = FirstPinTarget(insz, name)) }
    }

    /** Stores the PIN just chosen and opens the session (`login_with_new_pin`); a refusal propagates to the dialog. */
    suspend fun chooseFirstPin(pin: String) {
        val target = own.value.firstPin ?: return
        entry.session().loginWithNewPin(target.insz, pin)
        toast(ToastVariant.Success, text("pin_chosen"))
    }

    /** The first-PIN dialog succeeded: the session is open. */
    fun onFirstPinDone() {
        own.update { it.copy(firstPin = null) }
        viewModelScope.launch { afterLogin() }
    }

    /** The first-PIN dialog was dismissed. */
    fun cancelFirstPin() {
        own.update { it.copy(firstPin = null) }
    }

    // ── Texts ─────────────────────────────────────────────────────

    /** The screen text of a refusal, in the language of the till. */
    fun describeError(error: Throwable): String = entry.errors().text(error, language())

    private fun language(): AppLanguage = settings.language.value

    private fun text(
        key: String,
        vararg vars: Pair<String, Any>,
    ): String = entry.catalog().text(key, language(), vars.toMap())

    private fun toast(
        variant: ToastVariant,
        message: String,
        ttlMs: Long = DEFAULT_TOAST_TTL_MS,
    ) {
        entry.toasts().show(message, variant, ttlMs)
    }

    private fun codeOf(error: Throwable): String? = (error as? PosException.Coded)?.code

    private companion object {
        fun withSettings(
            base: LoginUiState,
            engine: PosSettings?,
            training: Boolean,
            reader: BadgeSettingsView?,
        ): LoginUiState =
            base.copy(
                badgeReaderOn = reader != null && reader.reader != READER_OFF,
                badgeLoginOn = reader != null && reader.reader != READER_OFF && reader.loginEnabled,
                footer = listOfNotNull(engine?.restaurantName, engine?.posId).filter { it.isNotEmpty() }.joinToString(" · "),
                version = engine?.posSwVersion.orEmpty().substringAfterLast('/'),
                training = training,
            )
    }
}

/** Runs [block]; the answer or the failure it threw (cancellation is rethrown). */
@Suppress("TooGenericExceptionCaught")
private suspend fun <T> attempt(block: suspend () -> T): Result<T> =
    try {
        Result.success(block())
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        Result.failure(e)
    }
