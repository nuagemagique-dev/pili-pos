package dev.nuagemagique.pilipos.feature.webshop

import android.os.SystemClock
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.nuagemagique.pilipos.ui.input.TapGuard
import dev.nuagemagique.pilipos.ui.state.PosSettingsStore
import dev.nuagemagique.pilipos.ui.state.SessionStore
import dev.nuagemagique.pilipos.ui.state.WebshopOrdersStore
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import uniffi.pos_ffi.WebshopOrderSummary
import java.time.Clock
import java.time.Instant

/** After the alert comes up, how long its buttons ignore a tap that was aimed at the screen under it, in milliseconds. */
internal const val ALERT_HOLD_MS: Long = 1_000L

/** What the alert of the new online orders shows. */
internal data class OnlineAlertState(
    /** The order to answer now, the one that waits longest; null while the alert is closed. */
    val order: WebshopOrderSummary? = null,
    /** How many more wait behind it. */
    val more: Int = 0,
    val now: Instant = Instant.EPOCH,
    /** The minutes picked beside "Accepter", null for the proposed ones. */
    val minutes: Long? = null,
    /** "Refuser" was tapped: the reasons show. */
    val refusing: Boolean = false,
    val reason: RejectReason? = null,
    /** True while the answer goes to the engine. */
    val busy: Boolean = false,
    /** False for an Apprenti, who may not answer. */
    val canTakePayment: Boolean = true,
)

/**
 * State holder of the alert that a new online order raises over every staff screen, so that nobody has to look at the
 * board to see it (audit of the online tab, item 1).
 *
 * It shows the unanswered order that waits longest, unless the staff put it aside with "Plus tard" (kept in
 * [WebshopOrdersStore], so it holds from screen to screen). With [popsUp] false (a payment in progress, the board itself)
 * it opens only when asked for from the strip under the header; in training mode as well, where nothing can be accepted.
 * A tap made just as the alert comes up, or as another order takes its place, is ignored: it was meant for something else.
 */
internal class OnlineAlertModel(
    private val store: WebshopOrdersStore,
    private val session: SessionStore,
    settings: PosSettingsStore,
    private val popsUp: Boolean,
    private val clock: Clock = Clock.systemUTC(),
    uptime: () -> Long = SystemClock::elapsedRealtime,
) : ViewModel() {
    private data class Own(
        val now: Instant,
        val asked: Boolean = false,
        val minutes: Map<Long, Long> = emptyMap(),
        val refusing: Long? = null,
        val reason: RejectReason? = null,
        val busy: Boolean = false,
    ) {
        /** What the alert shows of the [waiting] orders; [payer] is false for an Apprenti. */
        fun over(
            waiting: List<WebshopOrderSummary>,
            payer: Boolean,
        ): OnlineAlertState {
            val order = waiting.firstOrNull()
            val refused = order != null && refusing == order.id
            return OnlineAlertState(
                order = order,
                more = (waiting.size - 1).coerceAtLeast(0),
                now = now,
                minutes = order?.let { minutes[it.id] },
                refusing = refused,
                reason = if (refused) reason else null,
                busy = busy,
                canTakePayment = payer,
            )
        }
    }

    private val own = MutableStateFlow(Own(clock.instant()))
    private val guard = TapGuard(uptime)

    /** What the alert draws. */
    val state: StateFlow<OnlineAlertState> =
        combine(
            combine(store.orders, store.aside) { orders, aside -> unanswered(orders).filterNot { it.id in aside } },
            session.currentUser,
            session.canTakePayment,
            settings.trainingMode,
            own,
        ) { waiting, user, payer, training, o ->
            val open = user != null && !training && (popsUp || o.asked)
            o.over(if (open) waiting else emptyList(), payer)
        }.stateIn(viewModelScope, SharingStarted.Eagerly, OnlineAlertState(now = own.value.now))

    init {
        viewModelScope.launch {
            state.map { it.order?.id }.distinctUntilChanged().collect { shown -> if (shown != null) guard.hold(ALERT_HOLD_MS) }
        }
    }

    /** Moves the countdown; the alert calls it every second while it is on screen. */
    fun tick() = own.update { it.copy(now = clock.instant()) }

    /** "Voir" on the strip under the header: the alert opens again, on every order still waiting. */
    fun open() {
        store.bringBack()
        own.update { it.copy(asked = true, now = clock.instant()) }
    }

    /** "Plus tard": the orders waiting now go to the strip under the header; the next new one raises the alert again. */
    fun later() =
        guard.tap(own.value.busy) {
            store.putAside(unanswered(store.orders.value).map { it.id })
            own.update { it.copy(asked = false, refusing = null) }
        }

    /** A time beside "Accepter" is picked: the button shows it, and sends it. */
    fun pickMinutes(minutes: Long) {
        val order = state.value.order ?: return
        if (guard.open()) own.update { it.copy(minutes = it.minutes + (order.id to minutes)) }
    }

    /** "Accepter": the engine signs the order with the time the button shows. */
    fun accept() {
        val shown = state.value
        val order = shown.order?.takeIf { shown.canTakePayment && !WebshopRules.needsReview(it) } ?: return
        answer { store.acceptOrder(order, shown.now, shown.minutes) }
    }

    /** "Refuser": the reasons take the place of the order. */
    fun askReject() {
        val shown = state.value
        val order = shown.order?.takeIf { shown.canTakePayment } ?: return
        guard.tap(own.value.busy) { own.update { it.copy(refusing = order.id, reason = null) } }
    }

    /** A reason is picked (a second tap picks another one). */
    fun pickReason(reason: RejectReason) {
        if (guard.open()) own.update { it.copy(reason = reason) }
    }

    /** "Retour" from the reasons. */
    fun keepOrder() = guard.tap(own.value.busy) { own.update { it.copy(refusing = null) } }

    /** The refusal is confirmed; nothing is sent before a reason is picked. */
    fun reject() {
        val shown = state.value
        val order = shown.order ?: return
        val reason = shown.reason ?: return
        answer { store.rejectOrder(order, reason.code) }
    }

    /** One answer at a time; the store shows a refusal as a toast and the order then stays. */
    private fun answer(send: suspend () -> Boolean) =
        guard.tap(own.value.busy) {
            own.update { it.copy(busy = true) }
            viewModelScope.launch {
                try {
                    val done = send()
                    // During a payment one answer is what was asked for: the payment comes back.
                    if (done) own.update { it.copy(refusing = null, asked = false) }
                } finally {
                    own.update { it.copy(busy = false) }
                }
            }
        }

    companion object {
        /** The orders of [orders] nobody answered, the one that waits longest first. */
        fun unanswered(orders: List<WebshopOrderSummary>): List<WebshopOrderSummary> =
            WebshopRules.byStage(orders.filter(WebshopRules::canReject)).values.flatten()
    }
}

/** Runs [action] for a tap that counts: none while an answer is [busy] going out, nor right after another tap. */
private inline fun TapGuard.tap(
    busy: Boolean,
    action: () -> Unit,
) {
    if (busy || !open()) return
    hold()
    action()
}
