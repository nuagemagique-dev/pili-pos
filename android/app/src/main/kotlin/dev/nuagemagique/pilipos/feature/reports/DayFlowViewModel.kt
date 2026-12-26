package dev.nuagemagique.pilipos.feature.reports

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.ui.components.AmountEntryState
import dev.nuagemagique.pilipos.ui.components.NumPadKey
import dev.nuagemagique.pilipos.ui.feedback.ToastVariant
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import uniffi.pos_ffi.MoneyDirection
import java.time.Instant
import java.time.LocalDate

/**
 * State holder of "Ouvrir la journée" and "Fermer la journée" on the day tab: which step is on screen, the drawer count
 * and who is still on shift. It signs nothing of its own making: the count is the drawer declaration of the cash tab
 * (M133), a clock-out is the one of the settings, and the Z stays with [ReportsViewModel] and its two taps. Every step
 * can be left undone; only the engine refuses.
 */
@Suppress("TooManyFunctions") // One entry per button of the flow.
internal class DayFlowViewModel(
    private val entry: ReportsEntryPoint,
    private val now: () -> Instant = Instant::now,
) : ViewModel() {
    private val own = MutableStateFlow(DayFlowState())

    /** What the day tab and the flow draw. */
    val state: StateFlow<DayFlowState> =
        combine(own, entry.session().isManager) { base, manager -> if (manager) base.copy(manager = true) else DayFlowState() }
            .stateIn(viewModelScope, SharingStarted.Eagerly, DayFlowState())

    /** Reads whether the day still has to be opened; a till that does not answer offers nothing. */
    fun refreshOffer() {
        if (!entry.session().isManager.value) return
        viewModelScope.launch {
            val offer =
                attempt {
                    val today = SalesRange.calendarToday(now())
                    val (position, history, first) =
                        entry.gateway().call { engine ->
                            Triple(engine.getCashPosition(), engine.listZReports(), engine.salesReport(today, today))
                        }
                    val business = first.businessDate
                    // Past midnight the day in progress is still yesterday's.
                    val report =
                        if (business == today) first else entry.gateway().call { engine -> engine.salesReport(business, business) }
                    DayFlowRules.offerOpening(position, history.firstOrNull(), report)
                }.getOrDefault(false)
            own.update { it.copy(offerOpening = offer) }
        }
    }

    // ── Moving through the steps ──────────────────────────────────

    /** "Ouvrir la journée". */
    fun open() = start(DayFlow(DayFlowKind.OPEN))

    /** "Fermer la journée"; [lastReport] is the report the day tab shows now. */
    fun close(lastReport: ReportOutcome?) = start(DayFlow(DayFlowKind.CLOSE, reportBefore = lastReport))

    private fun start(flow: DayFlow) {
        if (!entry.session().isManager.value || own.value.flow != null) return
        own.update { it.copy(flow = flow) }
        load(flow.step)
    }

    /** Leaves the flow where it is: what was signed stays signed, nothing else happened. */
    fun quit() {
        if (own.value.flow?.busy == true) return
        own.update { it.copy(flow = null) }
        refreshOffer()
    }

    /** The next step, the one on screen being [done] or skipped. The last step has no next one. */
    fun next(done: Boolean) = move(1) { it.copy(done = if (done) it.done + it.step else it.done - it.step) }

    /** The step before. */
    fun back() = move(-1) { it }

    private fun move(
        by: Int,
        leave: (DayFlow) -> DayFlow,
    ) {
        val flow = own.value.flow?.takeIf { it.kind == DayFlowKind.CLOSE && !it.busy } ?: return
        val step = DayStep.entries.getOrNull(flow.step.ordinal + by) ?: return
        own.update { it.copy(flow = leave(flow).copy(step = step)) }
        load(step)
    }

    private fun load(step: DayStep) {
        viewModelScope.launch {
            when (step) {
                DayStep.ORDERS -> Unit
                DayStep.DRAWER -> loadPosition()
                DayStep.STAFF -> loadShifts()
                DayStep.Z -> loadSales()
            }
        }
    }

    // ── Drawer ────────────────────────────────────────────────────

    private suspend fun loadPosition() {
        val position = attempt { entry.gateway().call { engine -> engine.getCashPosition() } }.getOrNull()
        editDrawer { if (it.signedCents == null) it.copy(position = position) else it }
    }

    /** A key of the pad. */
    fun press(key: NumPadKey) =
        editDrawer { if (it.signedCents == null) it.copy(entry = it.entry.press(key), empty = false) else it }

    /** "Tiroir vide": a count of zero, said on purpose. */
    fun emptyDrawer() = editDrawer { if (it.signedCents == null) it.copy(entry = AmountEntryState(), empty = true) else it }

    private fun editDrawer(change: (DrawerCount) -> DrawerCount) = editFlow { it.copy(drawer = change(it.drawer)) }

    private fun editFlow(change: (DayFlow) -> DayFlow) {
        own.update { it.copy(flow = it.flow?.let(change)) }
    }

    /**
     * "Enregistrer le comptage": the drawer declaration (M133) with the amount on the pad. Signed, the closing goes on to
     * the next step and the opening is finished; refused, the amount stays on the pad with the reason in a toast.
     */
    fun saveCount() {
        val insz = entry.session().currentUser.value?.insz
        val flow = own.value.flow?.takeIf { !it.busy && it.step == DayStep.DRAWER && it.drawer.signedCents == null }
        val cents = flow?.drawer?.enteredCents
        if (insz == null || cents == null) return
        editFlow { it.copy(busy = true) }
        viewModelScope.launch {
            val signed = declare(insz, cents)
            editFlow { current ->
                val drawer = current.drawer
                current.copy(
                    busy = false,
                    drawer = if (signed) drawer.copy(signedCents = cents, signedGapCents = drawer.gapCents) else drawer,
                )
            }
            if (signed) if (flow.kind == DayFlowKind.OPEN) quit() else next(done = true)
        }
    }

    private suspend fun declare(
        insz: String,
        cents: Long,
    ): Boolean =
        signed("cash_failed") {
            val result =
                entry.gateway().call { engine ->
                    // A count of the drawer never opens it.
                    engine.moneyInOut(insz, cents, MoneyDirection.DECLARATION, CashRules.DECLARATION_REASON, false)
                }
            Answer(result.success, result.error, text(if (result.recovered) "cash_already_recorded" else "cash_declared"))
        }

    // ── Staff ─────────────────────────────────────────────────────

    private suspend fun loadShifts() {
        val self = entry.session().currentUser.value?.insz
        val list =
            attempt {
                val (users, shifts) = entry.gateway().call { engine -> engine.listUsers() to engine.listOpenShifts() }
                val names = users.associate { it.insz to it.name }
                shifts.map { OnShift(it.userInsz, names[it.userInsz] ?: it.userInsz, it.startedAt, it.userInsz == self) }
            }.getOrNull()
        editFlow { it.copy(onShift = list) }
    }

    /** "Départ": the clock-out a manager registers, as on the settings screen. The list is read again whatever happens. */
    fun clockOut(person: OnShift) {
        val flow = own.value.flow
        if (flow == null || flow.busy || person.self) return
        editFlow { it.copy(busy = true) }
        viewModelScope.launch {
            signed(null) {
                val result = entry.gateway().call { engine -> engine.clockOutEmployee(person.insz) }
                Answer(result.success, result.error, text("settings_presence_done_out", mapOf("name" to person.name)))
            }
            loadShifts()
            editFlow { it.copy(busy = false) }
        }
    }

    // ── Z ─────────────────────────────────────────────────────────

    private suspend fun loadSales() {
        val today = SalesRange.calendarToday(now())
        // The period in progress may have started the day before.
        val from = LocalDate.parse(today).minusDays(1L).toString()
        val sales = attempt { entry.gateway().call { engine -> engine.salesReport(from, today) } }.getOrNull()
        editFlow { it.copy(salesCents = sales?.let(DayFlowRules::openSalesCents)) }
    }

    // ── Helpers ───────────────────────────────────────────────────

    private class Answer(
        val success: Boolean,
        val error: String?,
        val message: String,
    )

    /** Runs a signature and tells its answer in a toast; [failedKey] is the text of a refusal without a reason. */
    private suspend fun signed(
        failedKey: String?,
        sign: suspend () -> Answer,
    ): Boolean =
        attempt { sign() }.fold(
            onSuccess = { answer ->
                when {
                    answer.success -> entry.toasts().show(answer.message, ToastVariant.Success)
                    answer.error.isNullOrEmpty() && failedKey != null -> entry.toasts().show(text(failedKey), ToastVariant.Error)
                    else -> entry.errors().showRaw(answer.error, language())
                }
                answer.success
            },
            onFailure = {
                entry.errors().show(it, language())
                false
            },
        )

    private fun language(): AppLanguage = entry.settings().language.value

    private fun text(
        key: String,
        params: Map<String, Any> = emptyMap(),
    ): String = entry.catalog().text(key, language(), params)
}

/** Runs [block]; a failure of the engine is a result, a cancellation is not. */
@Suppress("TooGenericExceptionCaught")
private suspend fun <T> attempt(block: suspend () -> T): Result<T> =
    try {
        Result.success(block())
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        Result.failure(e)
    }
