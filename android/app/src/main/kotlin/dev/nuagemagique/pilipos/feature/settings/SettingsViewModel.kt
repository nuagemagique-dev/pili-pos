package dev.nuagemagique.pilipos.feature.settings

import android.os.SystemClock
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.nav.SettingsEntry
import dev.nuagemagique.pilipos.ui.components.NumPadKey
import dev.nuagemagique.pilipos.ui.feedback.ToastVariant
import dev.nuagemagique.pilipos.ui.input.TapGuard
import dev.nuagemagique.pilipos.ui.state.KeptPin
import dev.nuagemagique.pilipos.ui.state.ProductLabel
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import uniffi.pos_ffi.BadgeOverview
import uniffi.pos_ffi.BadgeSettingsView
import uniffi.pos_ffi.CreateUserInput
import uniffi.pos_ffi.Integrations
import uniffi.pos_ffi.MailStatus
import uniffi.pos_ffi.PosSettings
import uniffi.pos_ffi.TablePlan
import uniffi.pos_ffi.TakeawayNumbering
import uniffi.pos_ffi.User

/** How many ticket deliveries the list asks for (`listTicketDeliveries(50)` of `SettingsView.vue`). */
private const val DELIVERIES_LIMIT: Long = 50L

/** Lifetime of the toast that reports a refused training switch, in milliseconds (6000 in `SettingsView.vue`). */
private const val TRAINING_TOAST_MS: Long = 6000L

/** Lifetime of the toast of a refused presence registration, in milliseconds (6000 in `SettingsView.vue`). */
private const val PRESENCE_TOAST_MS: Long = 6000L

/** An INSZ has 11 digits. */
internal const val INSZ_LENGTH: Int = 11

/** What the session, the settings store and the integrations store say, gathered before the screen state is built. */
private data class Shared(
    val user: User?,
    val manager: Boolean,
    val engine: PosSettings?,
    val training: Boolean,
    /** The terminal default language, the one the Settings panel shows as chosen. */
    val language: AppLanguage,
)

/** What the badge store holds: the reader setting and the badge list. */
private data class BadgeStores(
    val settings: BadgeSettingsView?,
    val overview: BadgeOverview?,
)

/** The product label, the mail status and the FDM connection, gathered before the screen state is built. */
private data class Pieces(
    val label: ProductLabel,
    val mail: MailStatus?,
    val fdmConnected: Boolean,
    val addBeep: Boolean,
)

/**
 * State holder of the settings screen, a port of the script of `ui/src/views/SettingsView.vue` and of
 * `IntegrationSwitch.vue` (the HubRise panel has its own [HubriseViewModel]).
 *
 * The engine owns every rule (who may create a user, the PIN checks, the refusal to switch HubRise off while
 * online orders are unsettled): this calls it through the shared stores and the gateway and keeps what the screen
 * shows. A refusal is turned into text with the [ErrorPresenter][dev.nuagemagique.pilipos.ui.feedback.ErrorPresenter]
 * in the language of the till. The remote support section of the Vue view is not ported (no remote support in v1).
 *
 * PIN dialogs (`PinDialog`): in [SettingsUiState.pin] the screen shows, by [SettingsPinFlow.stage],
 * `PinMode.Choose` calling [submitChosenPin] or `PinMode.Verify` calling [confirmWithManagerPin]; both throw the
 * engine refusal for the dialog to display. [onPinDone] is the `onDone` of an own-PIN dialog and of the manager
 * confirmation; the choose dialog of another employee or of a new manager passes a no-op, because
 * [submitChosenPin] has already moved on to the confirmation.
 */
@Suppress("TooManyFunctions") // One entry per action of the screen, as the script of SettingsView.vue.
internal class SettingsViewModel(
    private val entry: SettingsFeatureEntryPoint,
    uptime: () -> Long = SystemClock::elapsedRealtime,
) : ViewModel() {
    // The presence button turns from "in" to "out" under the finger: a double tap does not clock out again.
    private val presenceGuard = TapGuard(uptime)
    private val settings = entry.settings()
    private val session = entry.session()
    private val integrations = entry.integrations()
    private val delivery = entry.delivery()
    private val badges = entry.badges()
    private val own = MutableStateFlow(SettingsUiState())

    /** The badge half of the screen: reader panel, enrolment, removal. */
    val badge: SettingsBadgeModel = SettingsBadgeModel(entry, own, viewModelScope) { loadUsers() }

    /** What the screen draws. */
    val state: StateFlow<SettingsUiState> =
        combine(
            combine(
                session.currentUser,
                session.isManager,
                settings.settings,
                settings.trainingMode,
                settings.terminalLanguage,
                ::Shared,
            ),
            combine(settings.productLabel, delivery.mailStatus, entry.fdm().state.map { it.connected }, settings.addBeep, ::Pieces),
            integrations.state,
            combine(badges.settings, badges.overview, ::BadgeStores),
            own,
        ) { shared, pieces, switch, stored, base ->
            build(base, shared, pieces, switch, stored)
        }.stateIn(
            viewModelScope,
            SharingStarted.Eagerly,
            build(
                own.value,
                currentShared(),
                currentPieces(),
                integrations.state.value,
                BadgeStores(badges.settings.value, badges.overview.value),
            ),
        )

    init {
        // onMounted of the Vue view: load everything once the engine answers.
        viewModelScope.launch {
            entry.gateway().ready.collect { ready -> if (ready) refresh() }
        }
        // A badge registered someone's arrival or departure: who is on shift changed (`watch(presenceVersion)`).
        viewModelScope.launch {
            badges.presenceVersion.drop(1).collect { loadUsers() }
        }
        viewModelScope.launch {
            session.staffSwitch.collect { option ->
                own.update { it.copy(badge = it.badge.copy(managersByBadge = option.enabled)) }
            }
        }
    }

    override fun onCleared() {
        badge.clear()
    }

    // ── Loading ───────────────────────────────────────────────────

    /** Loads the employees, the mail status, the deliveries and the HubRise switch again. */
    suspend fun refresh() {
        settings.load()
        badges.load()
        integrations.load()
        loadUsers()
        refreshMailStatus()
        loadDeliveries()
        loadTablePlan()
        loadTakeawayFirst()
        loadKitchenPrinting()
    }

    /** Reads the kitchen printing switch (managers only); a failure leaves the panel out. */
    suspend fun loadKitchenPrinting() {
        if (!session.isManager.value) return
        attempt { entry.gateway().call { engine -> engine.getKitchenPrinting() } }
            .onSuccess { on -> own.update { it.copy(kitchenPrinting = on) } }
    }

    /** Switches the bar and kitchen slips on or off; a refusal is shown as a toast and the panel keeps its value. */
    fun setKitchenPrinting(on: Boolean) {
        if (own.value.kitchenPrinting == on) return
        viewModelScope.launch {
            attempt { entry.gateway().call { engine -> engine.setKitchenPrinting(on) } }
                .onSuccess { stored -> own.update { it.copy(kitchenPrinting = stored) } }
                .onFailure { error -> entry.toasts().show(describe(error), ToastVariant.Error) }
        }
    }

    /** Reads the number the first takeaway of a day gets (managers only); a failure leaves the row empty. */
    suspend fun loadTakeawayFirst() {
        if (!session.isManager.value) return
        attempt { entry.gateway().call { engine -> engine.getTakeawayNumbering() } }
            .onSuccess { numbering -> own.update { it.copy(takeawayFirst = numbering.firstNumber) } }
    }

    /** Reads the table plan; a failure keeps the panel as it was. */
    suspend fun loadTablePlan() {
        attempt { entry.gateway().call { engine -> engine.getTablePlan() } }
            .onSuccess { plan -> own.update { it.copy(tablePlan = planState(plan)) } }
    }

    /**
     * Lists the employees and the open shifts together (`loadWorkers`); a failure of either keeps the previous
     * state. Run after every action of the panel.
     */
    suspend fun loadUsers() {
        val users = attempt { entry.gateway().call { engine -> engine.listUsers() } }
        val shifts = attempt { entry.gateway().call { engine -> engine.listOpenShifts() } }
        // The badges are listed with the employees (a manager's call); all three answer or the screen keeps its state.
        val linked = if (session.isManager.value) attempt { badges.fetchOverview() } else null
        val badgesOk = linked == null || linked.isSuccess
        if (users.isSuccess && shifts.isSuccess && badgesOk) {
            val open = shifts.getOrThrow().associate { it.userInsz to it.startedAt }
            own.update { it.copy(users = users.getOrThrow(), openShifts = open) }
            linked?.getOrNull()?.let(badges::publishOverview)
        }
    }

    /** Asks the engine whether the mail service is configured and reachable (through the delivery store). A failure gives no status. */
    suspend fun refreshMailStatus() {
        delivery.refreshMailStatus()
    }

    /** Lists the last ticket deliveries; a failure gives an empty list (`loadDeliveries`). */
    suspend fun loadDeliveries() {
        own.update { it.copy(deliveriesLoading = true) }
        val list =
            attempt { entry.gateway().call { engine -> engine.listTicketDeliveries(DELIVERIES_LIMIT) } }
                .getOrDefault(emptyList())
        own.update { it.copy(deliveries = list, deliveriesLoading = false) }
    }

    /** The refresh button of the deliveries list. */
    fun reloadDeliveries() {
        viewModelScope.launch { loadDeliveries() }
    }

    // ── Rows (UI-PD308) ───────────────────────────────────────────

    /** The settings rows [isManager] may see, in the order of `NavRegistry.settingsEntries`. */
    fun rows(isManager: Boolean): List<SettingsEntry> = visibleRows(entry.registry().settingsEntries, isManager)

    // ── Training, language, product label ────────────────────────

    /** The training mode was asked for by "Premier service". */
    private var lessonWanted = false

    /**
     * The training switch: the first tap opens a confirmation dialog ("Activer le mode formation ?", UX review
     * 2026-12-18 section 8.1; it was a 5 s arm inside the switch), its confirm button calls this again and turns
     * training off, or opens the manager's PIN dialog to turn it on (while one tap switches staff, only when the
     * engine still wants the PIN). [cancelTraining] closes the dialog. The engine
     * refuses the switch while an order is open and checks the PIN; a refusal of the turn off is shown as a toast.
     */
    fun toggleTraining() {
        if (!own.value.trainingArmed) {
            lessonWanted = false
            own.update { it.copy(trainingArmed = true) }
            return
        }
        disarmTraining()
        if (!settings.trainingMode.value) {
            if (entry.session().staffSwitch.value.enabled) startTraining() else own.update { it.copy(trainingPin = true) }
            return
        }
        viewModelScope.launch {
            attempt { settings.setTrainingMode(false) }
                .onFailure { entry.errors().show(it, language(), ttlMs = TRAINING_TOAST_MS) }
        }
    }

    private fun startTraining() {
        viewModelScope.launch {
            attempt { settings.setTrainingMode(true) }.onSuccess { startWantedLesson() }.onFailure { failure ->
                if (KeptPin.isRequired(failure)) {
                    own.update { it.copy(trainingPin = true) }
                } else {
                    entry.errors().show(failure, language(), ttlMs = TRAINING_TOAST_MS)
                }
            }
        }
    }

    /** "Annuler" of the training confirmation: nothing changes. */
    fun cancelTraining() {
        lessonWanted = false
        disarmTraining()
    }

    private fun disarmTraining() {
        own.update { it.copy(trainingArmed = false) }
    }

    /** The manager's PIN typed to turn training mode on; a refusal is thrown for the dialog to display. */
    suspend fun enableTraining(pin: String) {
        settings.setTrainingMode(true, pin)
        startWantedLesson()
    }

    /**
     * "Premier service": the lesson starts at once in training mode; otherwise it starts when the training mode does,
     * after the question and the PIN of its own switch.
     */
    fun startLesson() {
        if (settings.trainingMode.value) {
            entry.lesson().start()
        } else {
            lessonWanted = true
            own.update { it.copy(trainingArmed = true) }
        }
    }

    private fun startWantedLesson() {
        if (lessonWanted) entry.lesson().start()
        lessonWanted = false
    }

    /** The training PIN dialog finished or was cancelled. */
    fun closeTrainingPin() {
        lessonWanted = false
        own.update { it.copy(trainingPin = false) }
    }

    /** Chooses the language of the texts (the order screen reloads its own menu, UI-PD303). */
    fun setLanguage(language: AppLanguage) {
        settings.setLanguage(language)
    }

    /** Chooses what the product tiles show. */
    fun setProductLabel(label: ProductLabel) {
        settings.setProductLabel(label)
    }

    /** Switches the beep on each add on or off (this terminal only). */
    fun setAddBeep(on: Boolean) {
        settings.setAddBeep(on)
    }

    // ── New employee ──────────────────────────────────────────────

    /** The name field. */
    fun setNewName(name: String) {
        own.update { it.copy(form = it.form.copy(name = name)) }
    }

    /** The INSZ field: digits only, at most [INSZ_LENGTH] (`inputmode="numeric" maxlength="11"`). */
    fun setNewInsz(insz: String) {
        own.update { it.copy(form = it.form.copy(insz = insz.filter { c -> c in '0'..'9' }.take(INSZ_LENGTH))) }
    }

    /** The role buttons. */
    fun setNewRole(role: NewRole) {
        own.update { it.copy(form = it.form.copy(role = role)) }
    }

    /**
     * The add button (`addWorker`). A missing name or INSZ, or an INSZ that is not 11 digits, is refused here. A
     * manager needs a first PIN confirmed by the creating manager: the PIN flow opens; any other role is created
     * at once.
     */
    fun addEmployee() {
        val form = own.value.form
        val name = form.name.trim()
        val problem =
            when {
                name.isEmpty() || form.insz.isEmpty() -> text("settings_err_name_insz_required")
                form.insz.length != INSZ_LENGTH -> text("settings_err_11_digits_required")
                else -> null
            }
        if (problem != null) {
            own.update { it.copy(form = it.form.copy(error = problem)) }
            return
        }
        own.update { it.copy(form = it.form.copy(error = null)) }
        if (form.role == NewRole.Admin) {
            own.update { it.copy(pin = SettingsPinFlow(PinPurpose.NewManager, form.insz, name)) }
            return
        }
        viewModelScope.launch {
            val input = CreateUserInput(form.insz, name, form.role.engineRole, null, null, form.role.presenceOnly)
            attempt { entry.gateway().call { engine -> engine.createUser(input) } }
                .fold(
                    onSuccess = {
                        own.update { it.copy(form = it.form.copy(name = "", insz = "")) }
                        loadUsers()
                    },
                    onFailure = { failure -> own.update { it.copy(form = it.form.copy(error = describe(failure))) } },
                )
        }
    }

    // ── Presence (event S, registered by a manager) ───────────────

    /**
     * The presence button of [user] (`togglePresence`): clocks them in when off shift, out when on shift. Ignored
     * while the buttons are off ([SettingsUiState.presenceBlock]) or another call runs. The engine signs the S event
     * of the employee; a refused FDM is shown with the FDM texts and a refusal code with its text; the panel is
     * read again whatever happens.
     */
    fun togglePresence(user: User) {
        val now = state.value
        if (now.presenceBlock != null || now.presenceBusy != null || !presenceGuard.open()) return
        val clockIn = !now.openShifts.containsKey(user.insz)
        own.update { it.copy(presenceBusy = user.insz) }
        viewModelScope.launch {
            attempt {
                entry.gateway().call { engine ->
                    if (clockIn) engine.clockInEmployee(user.insz) else engine.clockOutEmployee(user.insz)
                }
            }.fold(
                onSuccess = { result ->
                    if (result.success) {
                        val key = if (clockIn) "settings_presence_done_in" else "settings_presence_done_out"
                        entry.toasts().show(text(key, mapOf("name" to user.name)), ToastVariant.Success)
                    } else {
                        entry.errors().showRaw(result.error, language(), ttlMs = PRESENCE_TOAST_MS)
                    }
                },
                onFailure = { entry.errors().show(it, language(), ttlMs = PRESENCE_TOAST_MS) },
            )
            presenceGuard.hold()
            own.update { it.copy(presenceBusy = null) }
            loadUsers()
        }
    }

    // ── Deactivation (two taps) ───────────────────────────────────

    /**
     * The deactivate button of the employee [insz]: the first tap arms it, the second one deactivates. The
     * operator cannot deactivate himself (the screen shows no button).
     */
    fun deactivate(insz: String) {
        if (isSelf(insz)) return
        if (own.value.confirmDeactivate != insz) {
            own.update { it.copy(confirmDeactivate = insz) }
            return
        }
        own.update { it.copy(confirmDeactivate = null) }
        viewModelScope.launch {
            attempt { entry.gateway().call { engine -> engine.deactivateUser(insz) } }.fold(
                onSuccess = { loadUsers() },
                onFailure = { failure -> own.update { it.copy(form = it.form.copy(error = describe(failure))) } },
            )
        }
    }

    /** Drops the armed state of the deactivate button. */
    fun cancelDeactivate() {
        own.update { it.copy(confirmDeactivate = null) }
    }

    // ── PIN flow ──────────────────────────────────────────────────

    /** The PIN button of the employee [user] (`openPin`): the own PIN or another employee's. */
    fun openPin(user: User) {
        val purpose = if (isSelf(user.insz)) PinPurpose.Own else PinPurpose.Other
        // While one tap switches staff, the open session does not prove who taps: the own PIN is confirmed too.
        val confirmed = purpose != PinPurpose.Own || session.staffSwitch.value.enabled
        own.update { it.copy(pin = SettingsPinFlow(purpose, user.insz, user.name, confirmed = confirmed)) }
    }

    /** Closes the PIN dialogs without saving (`closePin`). */
    fun closePin() {
        own.update { it.copy(pin = null) }
    }

    /**
     * The PIN typed twice in the choose dialog. Your own PIN is saved at once (`set_pin`, no operator PIN) and
     * confirmed by a toast, unless one tap switches staff ([SettingsPinFlow.confirmed]); another employee's or a new
     * manager's is kept and the manager's own PIN is asked next.
     * A refusal is thrown for the dialog.
     */
    suspend fun submitChosenPin(pin: String) {
        val flow = own.value.pin ?: return
        if (!flow.confirmed) {
            entry.gateway().call { engine -> engine.setPin(flow.insz, pin, null) }
            entry.toasts().show(text("pin_changed"), ToastVariant.Success)
        } else {
            own.update { current -> current.copy(pin = current.pin?.copy(stage = PinStage.ConfirmWithManager, chosen = pin)) }
        }
    }

    /**
     * The manager's own PIN, typed once to confirm (`confirmWithManagerPin`): sets the PIN of another employee, or
     * creates the new manager with the chosen first PIN. A refusal (wrong PIN, locked) is thrown for the dialog.
     */
    suspend fun confirmWithManagerPin(operatorPin: String) {
        val flow = own.value.pin ?: return
        val chosen = flow.chosen.orEmpty()
        if (flow.purpose == PinPurpose.NewManager) {
            val input = CreateUserInput(flow.insz, flow.name, NewRole.Admin.code, chosen, operatorPin)
            entry.gateway().call { engine -> engine.createUser(input) }
            own.update { it.copy(form = it.form.copy(name = "", insz = "")) }
        } else {
            entry.gateway().call { engine -> engine.setPin(flow.insz, chosen, operatorPin) }
            if (flow.purpose == PinPurpose.Own) entry.toasts().show(text("pin_changed"), ToastVariant.Success)
        }
    }

    /** A PIN dialog finished: closes the flow and lists the employees again (`closePin(); loadWorkers()`). */
    fun onPinDone() {
        own.update { it.copy(pin = null) }
        viewModelScope.launch { loadUsers() }
    }

    // ── Table plan ────────────────────────────────────────────────

    /** The table plan field. */
    fun setTablePlanInput(text: String) {
        own.update { it.copy(tablePlan = it.tablePlan.copy(input = text, error = null)) }
    }

    /** The zone names field (UX audit T1). */
    fun setZoneNamesInput(text: String) {
        own.update { it.copy(tablePlan = it.tablePlan.copy(zoneNamesInput = text, error = null)) }
    }

    private fun planState(plan: TablePlan) = TablePlanState(plan.plan, plan.tableCount, plan.plan, plan.zoneNames)

    /** Saves the field as the table plan (managers only, the engine checks it); a refusal shows under the field. */
    fun saveTablePlan() {
        val input = own.value.tablePlan.input
        val zoneNames = own.value.tablePlan.zoneNamesInput
        viewModelScope.launch {
            attempt { entry.gateway().call { engine -> engine.setTablePlan(input, zoneNames) } }
                .onSuccess { plan ->
                    own.update { it.copy(tablePlan = planState(plan)) }
                    // The screens that name a table by its number read the zones again (UX audit T1).
                    entry.order().applyTablePlan(plan)
                    entry.toasts().show(text("settings_tables_saved"), ToastVariant.Success)
                }.onFailure { error -> own.update { it.copy(tablePlan = it.tablePlan.copy(error = describe(error))) } }
        }
    }

    // ── First takeaway number (UX audit T2) ───────────────────────

    /** The "Modifier" button: opens the number pad on the current first number. */
    fun openTakeawayFirst() {
        val current = own.value.takeawayFirst ?: return
        own.update { it.copy(takeawayEntry = current.toString()) }
    }

    /** One key of the pad: digits only, at most three of them (1 to 999). */
    fun pressTakeawayFirst(key: NumPadKey) {
        own.update { s ->
            val typed = s.takeawayEntry ?: return@update s
            val next =
                when (key) {
                    NumPadKey.Clear -> ""
                    NumPadKey.Backspace -> typed.dropLast(1)
                    is NumPadKey.Digit -> if (typed.length < TAKEAWAY_FIRST_DIGITS) typed + key.digit else typed
                }
            s.copy(takeawayEntry = next)
        }
    }

    /** Closes the pad without saving. */
    fun cancelTakeawayFirst() = own.update { it.copy(takeawayEntry = null) }

    /** Saves the typed number; the engine checks the range again and a refusal is shown as a toast. */
    fun confirmTakeawayFirst() {
        val typed = own.value.takeawayEntry?.toIntOrNull() ?: return
        if (typed !in TAKEAWAY_FIRST_MIN..TAKEAWAY_FIRST_MAX) return
        own.update { it.copy(takeawayEntry = null) }
        viewModelScope.launch {
            attempt { entry.gateway().call { engine -> engine.setTakeawayNumbering(TakeawayNumbering(typed)) } }
                .onSuccess { stored ->
                    own.update { it.copy(takeawayFirst = stored.firstNumber) }
                    entry.toasts().show(text("settings_takeaway_first_saved"), ToastVariant.Success)
                }.onFailure { error -> entry.toasts().show(describe(error), ToastVariant.Error) }
        }
    }

    // ── HubRise switch ────────────────────────────────────────────

    /**
     * The HubRise button (`IntegrationSwitch.vue`). A tap while one is running is ignored. The engine refuses to
     * switch off while online orders are unsettled; the refusal is shown as a toast.
     */
    fun toggleHubrise() {
        if (own.value.hubrise.busy) return
        own.update { it.copy(hubrise = it.hubrise.copy(busy = true)) }
        viewModelScope.launch {
            attempt { integrations.setHubriseEnabled(!integrations.hubriseEnabled.value) }
                .onFailure { entry.errors().show(it, language()) }
            own.update { it.copy(hubrise = it.hubrise.copy(busy = false)) }
        }
    }

    // ── Texts ─────────────────────────────────────────────────────

    /** The screen text of a refusal, in the language of the till. */
    fun describe(error: Throwable): String = entry.errors().text(error, language())

    private fun isSelf(insz: String): Boolean = session.currentUser.value?.insz == insz

    private fun language(): AppLanguage = settings.language.value

    private fun text(key: String): String = entry.catalog().text(key, language())

    private fun text(
        key: String,
        vars: Map<String, Any>,
    ): String = entry.catalog().text(key, language(), vars)

    private fun currentPieces(): Pieces =
        Pieces(settings.productLabel.value, delivery.mailStatus.value, entry.fdm().state.value.connected, settings.addBeep.value)

    private fun currentShared(): Shared =
        Shared(
            session.currentUser.value,
            session.isManager.value,
            settings.settings.value,
            settings.trainingMode.value,
            settings.terminalLanguage.value,
        )

    private fun build(
        base: SettingsUiState,
        shared: Shared,
        pieces: Pieces,
        switch: Integrations?,
        stored: BadgeStores,
    ): SettingsUiState =
        base.copy(
            badge =
                base.badge.copy(
                    settings = stored.settings,
                    overview = stored.overview,
                    hasNfc = badges.hasNfc,
                    nfcEnabled = badges.nfcEnabled,
                ),
            rows = visibleRows(entry.registry().settingsEntries, shared.manager),
            isManager = shared.manager,
            currentInsz = shared.user?.insz,
            training = shared.training,
            language = shared.language,
            productLabel = pieces.label,
            addBeep = pieces.addBeep,
            mailStatus = pieces.mail,
            fdmConnected = pieces.fdmConnected,
            info = shared.engine,
            hubrise =
                base.hubrise.copy(
                    enabled = switch?.hubriseEnabled ?: false,
                    visible = (switch?.hubriseEnabled ?: false) || (switch?.onlineOrdersOpen ?: 0L) > 0L,
                    onlineOrdersOpen = switch?.onlineOrdersOpen ?: 0L,
                    log = switch?.hubriseLog.orEmpty(),
                ),
        )
}

/** Runs [block]; the answer or the failure it threw (cancellation is rethrown). */
@Suppress("TooGenericExceptionCaught")
internal suspend fun <T> attempt(block: suspend () -> T): Result<T> =
    try {
        Result.success(block())
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        Result.failure(e)
    }
