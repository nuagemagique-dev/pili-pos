package dev.nuagemagique.pilipos.feature.webshop

import android.os.SystemClock
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.ui.feedback.ERROR_TOAST_TTL_MS
import dev.nuagemagique.pilipos.ui.feedback.ToastVariant
import dev.nuagemagique.pilipos.ui.format.PosDateTime
import dev.nuagemagique.pilipos.ui.input.TapGuard
import dev.nuagemagique.pilipos.ui.state.SaleRefusedException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import timber.log.Timber
import uniffi.pos_ffi.OnlineOrdersStatus
import uniffi.pos_ffi.PosException
import uniffi.pos_ffi.WebshopOrderSummary
import java.time.Clock
import java.time.Instant
import java.time.temporal.ChronoUnit

/** How often the age of the new orders is refreshed, in milliseconds (15 s in `WebshopOrdersView.vue`). */
internal const val WEBSHOP_CLOCK_TICK_MS: Long = 15_000L

/** After the cards moved, how long a tap is taken for one aimed at the board as it was, in milliseconds. */
internal const val BOARD_SETTLE_MS: Long = 400L

/** A dialog of the board, by the id of the order it concerns (the order is looked up again when it is drawn). */
internal sealed interface WebshopDialog {
    /** The id of the order the dialog is about. */
    val orderId: Long

    /** "Refuser" asks for a reason, then a confirmation: the refusal is sent to the platform. */
    data class RejectConfirm(
        override val orderId: Long,
        /** The chip picked so far; the red button waits for one. */
        val reason: RejectReason? = null,
    ) : WebshopDialog

    /** The refund of a signed order HubRise cancelled, confirmed by the logged-in manager. */
    data class RefundConfirm(
        override val orderId: Long,
    ) : WebshopDialog

    /** "Annuler" an accepted order: the reason, then the PIN of the logged-in manager. */
    data class Cancel(
        override val orderId: Long,
        val reason: CancelReason? = null,
        /** The reason is confirmed: the PIN pad shows. */
        val askingPin: Boolean = false,
    ) : WebshopDialog

    /** The platform takes no cancellation from the POS: whom to call instead. */
    data class CancelByPhone(
        override val orderId: Long,
    ) : WebshopDialog

    /** The minutes to push the promised time forward by. */
    data class Delay(
        override val orderId: Long,
    ) : WebshopDialog

    /** The two tickets of an order that can be printed again. */
    data class Reprint(
        override val orderId: Long,
    ) : WebshopDialog
}

/** What the board asks of the navigation (UX audit O2). */
internal sealed interface WebshopEffect {
    /** Opens the checkout of the unpaid online order [orderId], on the card method when [card]. */
    data class OpenCheckout(
        val orderId: Long,
        val card: Boolean,
    ) : WebshopEffect
}

/** Why no new order arrives (the banner over the board). */
internal sealed interface LinkProblem {
    /** pili-api does not answer since [since], or never did (null). */
    data class Down(
        val since: Instant?,
    ) : LinkProblem

    /** pili-api refuses the token of this POS. */
    data object Refused : LinkProblem
}

/** One missed answer is no cut: the orders are asked for every 10 seconds. */
internal const val LINK_DOWN_AFTER_SECONDS = 60L

/** What [status] says of the link at [now]; null while the orders arrive. */
internal fun linkProblem(
    status: OnlineOrdersStatus,
    now: Instant,
): LinkProblem? {
    val since = status.sync.lastOkAt?.let(PosDateTime::parseTimestamp)
    val fresh = since != null && ChronoUnit.SECONDS.between(since, now) < LINK_DOWN_AFTER_SECONDS
    return when {
        !status.configured -> null
        status.authError -> LinkProblem.Refused
        status.sync.lastError == null || fresh -> null
        else -> LinkProblem.Down(since)
    }
}

/** What the webshop screen shows. */
internal data class WebshopUiState(
    /** The orders as the engine listed them last, in its order. */
    val orders: List<WebshopOrderSummary> = emptyList(),
    /** False when nobody is logged in: the screen shows an empty state and does not redirect (PD205). */
    val signedIn: Boolean = false,
    /** The name of the logged-in operator, who confirms a refund. */
    val operator: String = "",
    /** True for an administrator: only a manager refunds. */
    val isManager: Boolean = false,
    /** True for a manager or a Serveur (role cashier): an Apprenti may not accept, refuse, collect or complete. */
    val canTakePayment: Boolean = true,
    /** True when HubRise is switched on or online orders are still to settle; false shows the off state. */
    val hubriseVisible: Boolean = false,
    /** True while the list is being read. */
    val loading: Boolean = false,
    /** The text of the last failure of the list or of an action. */
    val error: String? = null,
    /** The ids of the orders an action is running on. */
    val busy: Set<Long> = emptySet(),
    /** The time the ages of the new orders are counted to. */
    val now: Instant = Instant.EPOCH,
    /** The third column shows the finished orders instead of the ready ones. */
    val showDone: Boolean = false,
    /** The open dialog, if any. */
    val dialog: WebshopDialog? = null,
    /** The minutes picked beside "Accepter", by order id; the proposed ones for the others. */
    val minutes: Map<Long, Long> = emptyMap(),
    /** Why no new order arrives, or null. */
    val link: LinkProblem? = null,
)

/**
 * State holder of the online orders screen, a port of the script of `ui/src/views/WebshopOrdersView.vue`.
 *
 * The orders, the busy marks and every webshop command live in [dev.nuagemagique.pilipos.ui.state.WebshopOrdersStore]; this
 * resolves what a card offers per order status ([WebshopRules]), keeps what only the screen knows (the third column,
 * the dialogs, the clock) and runs the button taps through the store. One action at a time:
 * a second tap while one still talks to the engine is ignored, as the `busyId` guard of the Vue view. A tap that comes
 * right after another, or right after the cards moved, is ignored too ([TapGuard]): it was aimed at a button that is no
 * longer there, and the one in its place may sign another order. The store shows
 * the refusals as toasts. The list is read when the screen opens or comes back with a user and HubRise visible
 * ([refresh]). It never navigates.
 */
@Suppress("LargeClass", "TooManyFunctions") // One function per button of the board.
internal class WebshopViewModel(
    private val entry: WebshopEntryPoint,
    private val clock: Clock = Clock.systemUTC(),
    uptime: () -> Long = SystemClock::elapsedRealtime,
) : ViewModel() {
    private val store = entry.webshop()
    private val session = entry.session()
    private val integrations = entry.integrations()

    private data class Own(
        val now: Instant,
        val showDone: Boolean = false,
        val dialog: WebshopDialog? = null,
        val busyId: Long? = null,
        val minutes: Map<Long, Long> = emptyMap(),
        val link: LinkProblem? = null,
    )

    private data class Remote(
        val orders: List<WebshopOrderSummary>,
        val loading: Boolean,
        val error: String?,
        val busy: Set<Long>,
        val visible: Boolean,
    )

    private val own = MutableStateFlow(Own(clock.instant()))
    private val guard = TapGuard(uptime)
    private val effectChannel = Channel<WebshopEffect>(Channel.BUFFERED)

    /** One-shot moves, each delivered once. */
    val effects: Flow<WebshopEffect> = effectChannel.receiveAsFlow()

    private val remote =
        combine(
            store.orders,
            store.loading,
            store.lastError,
            store.busyOrderIds,
            integrations.hubriseVisible,
            ::Remote,
        )

    /** What the screen draws. */
    val state: StateFlow<WebshopUiState> =
        combine(remote, own, session.currentUser, session.isManager, session.canTakePayment) { r, o, user, manager, payer ->
            WebshopUiState(
                orders = r.orders,
                signedIn = user != null,
                operator = user?.name.orEmpty(),
                isManager = manager,
                canTakePayment = payer,
                hubriseVisible = r.visible,
                loading = r.loading,
                error = r.error,
                busy = if (o.busyId == null) r.busy else r.busy + o.busyId,
                now = o.now,
                showDone = o.showDone,
                dialog = o.dialog,
                minutes = o.minutes,
                link = o.link,
            )
        }.stateIn(viewModelScope, SharingStarted.Eagerly, WebshopUiState(now = own.value.now))

    init {
        // The screen may open under a double tap made on the one before.
        guard.hold()
        viewModelScope.launch {
            var shown = store.orders.value
            store.orders.collect { now ->
                if (WebshopRules.cardsMoved(shown, now)) guard.hold(BOARD_SETTLE_MS)
                shown = now
            }
        }
    }

    /**
     * Moves the clock of the ages every [WEBSHOP_CLOCK_TICK_MS] until cancelled. The screen runs it while it is
     * composed (`onMounted` and `onUnmounted` of the Vue view), so nothing ticks on a screen that is gone. The link to
     * pili-api is looked at with it.
     */
    suspend fun runClock() {
        while (true) {
            checkLink()
            delay(WEBSHOP_CLOCK_TICK_MS)
            own.update { it.copy(now = clock.instant()) }
        }
    }

    /** Reads whether pili-api answers; an engine that does not say leaves the board as it is. */
    @Suppress("TooGenericExceptionCaught")
    private suspend fun checkLink() {
        if (!integrations.hubriseVisible.value) return
        try {
            val status = store.linkStatus()
            own.update { it.copy(link = linkProblem(status, clock.instant())) }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Timber.d(e, "Online orders link not read")
        }
    }

    /**
     * Reads the list in the background when there is a user and HubRise is visible: the screen opened or came back to
     * the front (`onMounted` of the Vue view). The store also follows the engine events by itself. The clock stood
     * still while the screen was away, so it is set first.
     */
    fun refresh() {
        own.update { it.copy(now = clock.instant()) }
        if (session.currentUser.value == null || !integrations.hubriseVisible.value) return
        viewModelScope.launch { store.fetchOrders() }
    }

    // ── Board ─────────────────────────────────────────────────────

    /** The "Terminees" button: the third column shows the finished orders, or the ready ones again. */
    fun toggleDone() {
        own.update { it.copy(showDone = !it.showDone) }
    }

    /** The screen moved the cards by itself (a list folded, a column scrolled): the next tap may be a double one. */
    fun boardMoved() = guard.hold()

    // ── Buttons of a card ─────────────────────────────────────────

    /**
     * The main button of [order] (`handlePrimary`): the action of its status. A refund first asks the manager to
     * confirm; the others run at once.
     */
    fun primary(order: WebshopOrderSummary) {
        val action = WebshopRules.nextAction(order, session.isManager.value) ?: return
        // An Apprenti's disabled buttons are not tapped; the engine would refuse them anyway.
        if (action.needsCashier && !session.canTakePayment.value) return
        tapWhenIdle {
            when (action) {
                PrimaryAction.REFUND -> own.update { it.copy(dialog = WebshopDialog.RefundConfirm(order.id)) }
                PrimaryAction.COLLECT_CASH -> openCheckout(order, card = false)
                else -> guarded(order.id) { perform(action, order) }
            }
        }
    }

    /** "Refuser": asks for a reason and a confirmation first (the refusal goes to the platform). */
    fun askReject(order: WebshopOrderSummary) {
        if (!WebshopRules.canReject(order) || !session.canTakePayment.value) return
        tapWhenIdle { own.update { it.copy(dialog = WebshopDialog.RejectConfirm(order.id)) } }
    }

    /** The operator picks [minutes] beside "Accepter" on [order]: the button then shows, and sends, that time. */
    fun pickMinutes(
        order: WebshopOrderSummary,
        minutes: Long,
    ) {
        // It holds nothing: "Accepter" may be tapped at once.
        if (!guard.open()) return
        own.update { it.copy(minutes = it.minutes + (order.id to minutes)) }
    }

    /**
     * "Annuler" on an accepted order: the reason and the PIN of a manager, or whom to call when the platform takes no
     * cancellation from the POS. Somebody else than a manager is told that one is needed.
     */
    fun askCancel(order: WebshopOrderSummary) {
        val dialog =
            when (WebshopRules.cancelOffer(order)) {
                CancelOffer.HERE -> WebshopDialog.Cancel(order.id)
                CancelOffer.BY_PHONE -> WebshopDialog.CancelByPhone(order.id)
                null -> return
            }
        tapWhenIdle {
            if (dialog is WebshopDialog.Cancel && !session.isManager.value) {
                warn(R.string.ui_webshop_cancel_manager)
            } else {
                own.update { it.copy(dialog = dialog) }
            }
        }
    }

    /** "Retarder": opens the choice of minutes while the kitchen works on [order]. */
    fun askDelay(order: WebshopOrderSummary) {
        if (!WebshopRules.canDelay(order)) return
        tap { own.update { it.copy(dialog = WebshopDialog.Delay(order.id)) } }
    }

    /** "Réimprimer": opens the choice of the two tickets of [order]. */
    fun askReprint(order: WebshopOrderSummary) {
        if (!WebshopRules.canReprint(order)) return
        tap { own.update { it.copy(dialog = WebshopDialog.Reprint(order.id)) } }
    }

    /**
     * "Encaisser carte" (`handleCollectCard`): the checkout opens for the order with Carte selected (UX audit O2), where
     * the amount, the terminal and the parts are handled; its sale is the handover of this order.
     */
    fun collectCard(order: WebshopOrderSummary) {
        if (!WebshopRules.canCollectByCard(order) || !session.canTakePayment.value) return
        tapWhenIdle { openCheckout(order, card = true) }
    }

    private fun openCheckout(
        order: WebshopOrderSummary,
        card: Boolean,
    ) {
        effectChannel.trySend(WebshopEffect.OpenCheckout(order.id, card))
    }

    /** "Vérifier à nouveau": pulls the online orders again and matches an order to check with the menu (`handleResync`). */
    fun resync(order: WebshopOrderSummary) {
        if (!WebshopRules.needsReview(order)) return
        tapWhenIdle { guarded(order.id) { store.resync() } }
    }

    // ── Dialogs ───────────────────────────────────────────────────

    /** Closes the open dialog without doing anything. */
    fun dismissDialog() = tap { own.update { it.copy(dialog = null) } }

    /** A reason chip of the refusal dialog is picked (a second tap picks another one). */
    fun pickRejectReason(reason: RejectReason) {
        // It holds nothing: the red button may be tapped at once.
        if (!guard.open()) return
        own.update { o -> (o.dialog as? WebshopDialog.RejectConfirm)?.let { o.copy(dialog = it.copy(reason = reason)) } ?: o }
    }

    /**
     * The refusal is confirmed. Nothing is sent before a reason is picked; the reason goes to pili-api as its code
     * ("other" sends none).
     */
    fun confirmReject() {
        val open = own.value.dialog as? WebshopDialog.RejectConfirm
        val reason = open?.reason
        if (reason == null) return
        tap {
            val order = takeDialogOrder<WebshopDialog.RejectConfirm>()
            if (order != null) guarded(order.id) { store.rejectOrder(order, reason.code) }
        }
    }

    /** A reason chip of the cancellation is picked (a second tap picks another one). */
    fun pickCancelReason(reason: CancelReason) {
        if (!guard.open()) return
        own.update { o -> (o.dialog as? WebshopDialog.Cancel)?.let { o.copy(dialog = it.copy(reason = reason)) } ?: o }
    }

    /** The reason is confirmed: the PIN pad takes the place of the reasons. Nothing happens before one is picked. */
    fun confirmCancel() {
        if ((own.value.dialog as? WebshopDialog.Cancel)?.reason == null) return
        tap { own.update { o -> (o.dialog as? WebshopDialog.Cancel)?.let { o.copy(dialog = it.copy(askingPin = true)) } ?: o } }
    }

    /**
     * Cancels the order of the open dialog with the manager's [pin]. A refusal is thrown for the pad to show, unless
     * the order is cancelled all the same (the FDM did not answer, its refund waits on the board): then the dialog
     * closes and the refusal is a toast.
     */
    suspend fun cancelWithPin(pin: String) {
        val dialog = own.value.dialog as? WebshopDialog.Cancel
        val order = store.orders.value.firstOrNull { it.id == dialog?.orderId }
        val insz = session.currentUser.value?.insz
        if (dialog == null || order == null || insz == null) return
        try {
            store.cancelOrder(order, insz, pin, dialog.reason?.code)
        } catch (e: PosException) {
            showOrThrow(e, order.id)
        } catch (e: SaleRefusedException) {
            showOrThrow(e, order.id)
        }
    }

    private fun showOrThrow(
        error: Exception,
        orderId: Long,
    ) {
        val now = store.orders.value.firstOrNull { it.id == orderId }
        if (now == null || WebshopRules.stageOf(now) != Stage.NEW) throw error
        entry.toasts().show(store.describe(error), ToastVariant.Error, ERROR_TOAST_TTL_MS)
    }

    /** The text of a refusal of [cancelWithPin]. */
    fun describe(error: Throwable): String = store.describe(error)

    /** The pad took the PIN: the dialog closes. */
    fun cancelDone() {
        guard.hold()
        own.update { it.copy(dialog = null) }
    }

    /** Prints the kitchen ticket of [order] from the red line of its card. */
    fun printMissingKitchen(order: WebshopOrderSummary) = tapWhenIdle { guarded(order.id) { store.printKitchen(order.id) } }

    /**
     * The refund is confirmed by the logged-in manager, whose INSZ is sent to the engine. Without a manager nothing
     * is sent and a warning is shown (`webshop_manager_needed`).
     */
    fun confirmRefund() =
        tap {
            val order = takeDialogOrder<WebshopDialog.RefundConfirm>() ?: return@tap
            val insz = session.currentUser.value?.insz
            if (!session.isManager.value || insz == null) {
                warn("webshop_manager_needed")
            } else {
                guarded(order.id) { store.refundOrder(order, insz) }
            }
        }

    /**
     * [minutes] more are promised to the customer, the time its button showed; the dialog closes. Not named `delay`: a member
     * of that name and type would hide the `delay` of the coroutines in [runClock], which then never pauses.
     */
    fun delayOrder(minutes: Long) =
        tap {
            val hubriseId = takeDialogOrder<WebshopDialog.Delay>()?.hubriseOrderId ?: return@tap
            viewModelScope.launch { attempt { store.delayByMinutes(hubriseId, minutes, own.value.now) } }
        }

    /** "Ticket cuisine": prints the kitchen ticket again; the dialog closes. */
    fun printKitchen() = reprint { store.printKitchen(it) }

    /** "Ticket client": prints the customer ticket again; the dialog closes. */
    fun printCustomer() = reprint { store.printCustomer(it) }

    private fun reprint(print: suspend (Long) -> Boolean) =
        tap {
            val order = takeDialogOrder<WebshopDialog.Reprint>() ?: return@tap
            viewModelScope.launch { attempt { print(order.id) } }
        }

    // ── Internals ─────────────────────────────────────────────────

    /** Runs [action] for a deliberate tap, and ignores the ones right after it. */
    private inline fun tap(action: () -> Unit) {
        if (!guard.open()) return
        guard.hold()
        action()
    }

    /** [tap], ignored as well while an action still talks to the engine: the cards move when it ends. */
    private inline fun tapWhenIdle(action: () -> Unit) {
        if (own.value.busyId == null) tap(action)
    }

    private suspend fun perform(
        action: PrimaryAction,
        order: WebshopOrderSummary,
    ): Boolean {
        val hubriseId = order.hubriseOrderId ?: return false
        return when (action) {
            PrimaryAction.ACCEPT -> store.acceptOrder(order, own.value.now, own.value.minutes[order.id])
            PrimaryAction.PREPARE -> store.startPreparation(hubriseId)
            PrimaryAction.READY -> store.markReady(hubriseId)
            PrimaryAction.OUT_FOR_DELIVERY -> store.markOutForDelivery(hubriseId)
            // Collecting opens the checkout (UX audit O2) and never reaches here.
            PrimaryAction.COLLECT_CASH -> false
            PrimaryAction.COMPLETE -> store.completeOrder(order)
            PrimaryAction.CLOSE_CANCELLED -> store.closeCancelledOrder(order)
            // The refund goes through its confirmation dialog.
            PrimaryAction.REFUND -> false
        }
    }

    /** Closes the dialog of type [T] and answers the order it was about, as the store lists it now. */
    private inline fun <reified T : WebshopDialog> takeDialogOrder(): WebshopOrderSummary? {
        val dialog = own.value.dialog as? T ?: return null
        own.update { it.copy(dialog = null) }
        return store.orders.value.firstOrNull { it.id == dialog.orderId }
    }

    /** Runs [block] when no other action is running (one at a time, as `busyId`); the busy mark stays until it ends. */
    private fun guarded(
        orderId: Long,
        block: suspend () -> Unit,
    ) {
        if (!takeBusy(orderId)) return
        viewModelScope.launch {
            try {
                attempt { block() }
            } finally {
                own.update { it.copy(busyId = null) }
            }
        }
    }

    private fun takeBusy(orderId: Long): Boolean {
        while (true) {
            val now = own.value
            if (now.busyId != null) return false
            if (own.compareAndSet(now, now.copy(busyId = orderId))) return true
        }
    }

    private fun warn(key: String) {
        entry.toasts().show(entry.catalog().text(key, entry.settings().language.value), ToastVariant.Warning)
    }

    private fun warn(id: Int) {
        entry.toasts().show(entry.catalog().text(id, entry.settings().language.value), ToastVariant.Warning)
    }

    /** Runs [block]; a failure the store did not already show is shown as an error toast (cancellation is rethrown). */
    @Suppress("TooGenericExceptionCaught")
    private suspend fun attempt(block: suspend () -> Any?) {
        try {
            block()
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            entry.errors().show(e, entry.settings().language.value)
        }
    }
}
