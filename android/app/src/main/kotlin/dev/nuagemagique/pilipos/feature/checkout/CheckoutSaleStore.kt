package dev.nuagemagique.pilipos.feature.checkout

import android.os.SystemClock
import dev.nuagemagique.pilipos.di.ApplicationScope
import dev.nuagemagique.pilipos.engine.EngineGateway
import dev.nuagemagique.pilipos.i18n.MessageCatalog
import dev.nuagemagique.pilipos.ui.feedback.ToastStore
import dev.nuagemagique.pilipos.ui.feedback.ToastVariant
import dev.nuagemagique.pilipos.ui.state.DeliveryStore
import dev.nuagemagique.pilipos.ui.state.EftStore
import dev.nuagemagique.pilipos.ui.state.OrderStore
import dev.nuagemagique.pilipos.ui.state.PosSettingsStore
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import uniffi.pos_ffi.CheckoutResult
import uniffi.pos_ffi.HandoverRequest
import uniffi.pos_ffi.PaymentPart
import uniffi.pos_ffi.SlipOutcome
import uniffi.pos_ffi.TicketDeliveryRequest
import java.util.concurrent.atomic.AtomicReference
import javax.inject.Inject
import javax.inject.Singleton

/** A sale sent to the engine: what the done step needs besides the engine's answer. */
internal data class SaleRequest(
    val orderId: Long,
    /** An unpaid online order collected at the checkout: the sale is its handover. */
    val online: Boolean,
    val parts: List<PaymentPart>,
    val delivery: TicketDeliveryRequest?,
    val totalCents: Long,
    /** The change of the last part when it is cash (shown on the done step). */
    val lastChangeCents: Long,
    /** A till takeaway (not an online order): the done step offers the next takeaway first. */
    val takeaway: Boolean = false,
    /** Paid in several parts, or the ticket of one person of a table. */
    val separately: Boolean = false,
)

/** How long the one-tap card payment of the cart waits for its checkout, in milliseconds. */
internal const val CARD_ARM_MS: Long = 5_000L

/** A second tap on the one-tap card payment within this time is the same tap, in milliseconds. */
internal const val CARD_DOUBLE_TAP_MS: Long = 1_000L

/** "Carte" was tapped in the cart of [orderId], whose total on screen was [totalCents], [at] this time. */
private data class ArmedCard(
    val orderId: Long,
    val totalCents: Long,
    val at: Long,
    val taken: Boolean = false,
)

/** A sale of [request]; [outcome] is null while the engine signs it. */
internal data class SaleRun(
    val request: SaleRequest,
    val outcome: Result<CheckoutResult>? = null,
)

/**
 * The sign call of a sale (review P34), run in the application scope as [EftStore] runs a terminal payment: a checkout
 * screen that goes away while the engine signs (the idle lock, the Lock button) no longer loses the answer of a sale
 * the engine signed and closed.
 *
 * Once the engine answers a signed sale, this store does what must happen whoever looks: the kitchen slip warning,
 * the sold order leaving the order store while it is still the one on screen (it cannot be submitted twice), the
 * sold order's terminal payments, and the ticket delivery choice while it is still the one sent with the sale (see
 * [settle]). The answer is then kept in [runs], by order id, until a checkout screen of that order [take]s it: the
 * screen that started the sale, or the next one opened on that order, draws the done step (or the refusal) from it.
 */
@Singleton
internal class CheckoutSaleStore
    @Inject
    @Suppress("LongParameterList") // Hilt constructor: the engine, the three stores a sale settles, the toast, its text, the scope.
    constructor(
        private val gateway: EngineGateway,
        private val order: OrderStore,
        private val eft: EftStore,
        private val delivery: DeliveryStore,
        private val toasts: ToastStore,
        private val catalog: MessageCatalog,
        private val settings: PosSettingsStore,
        @ApplicationScope private val scope: CoroutineScope,
    ) {
        private val mutableRuns = MutableStateFlow<Map<Long, SaleRun>>(emptyMap())

        /** The clock of the one-tap card payment, in milliseconds (a fake one in the tests). */
        internal var clock: () -> Long = SystemClock::elapsedRealtime
        private val armed = AtomicReference<ArmedCard?>(null)

        /**
         * "Carte" in the cart: the next checkout of [orderId] takes the whole [totalCents] by card without another tap.
         * It is kept in memory for [CARD_ARM_MS] and taken once, never in the route: a checkout Android restores later
         * charges nothing by itself.
         *
         * @return false for the second tap of a double tap, which does nothing
         */
        fun armCard(
            orderId: Long,
            totalCents: Long,
        ): Boolean {
            val now = clock()
            val last = armed.get()
            if (last != null && last.orderId == orderId && now - last.at < CARD_DOUBLE_TAP_MS) return false
            armed.set(ArmedCard(orderId, totalCents, now))
            return true
        }

        /** The checkout is opened for the operator to choose: a card payment asked before is forgotten. */
        fun disarm() = armed.set(null)

        /** The total the operator asked to take by card for [orderId] just now, once; null otherwise. */
        fun takeArmed(orderId: Long): Long? {
            val now = clock()
            val before = armed.getAndUpdate { it?.copy(taken = true) } ?: return null
            val usable = !before.taken && before.orderId == orderId && now - before.at <= CARD_ARM_MS && !pending(orderId)
            return before.totalCents.takeIf { usable }
        }

        /** The sales being signed, and the answers no checkout screen took yet, by order id. */
        val runs: StateFlow<Map<Long, SaleRun>> = mutableRuns.asStateFlow()

        /**
         * Sends the sale of [request] to the engine; false when a sale of that order is already being signed or
         * waits to be taken (nothing is sent twice).
         */
        fun start(request: SaleRequest): Boolean {
            var started = false
            mutableRuns.update { current ->
                if (current.containsKey(request.orderId)) {
                    current
                } else {
                    started = true
                    current + (request.orderId to SaleRun(request))
                }
            }
            if (!started) return false
            scope.launch {
                val outcome = attempt { sign(request) }
                outcome.onSuccess { if (it.success) settle(request, it) }
                mutableRuns.update { current -> current + (request.orderId to SaleRun(request, outcome)) }
            }
            return true
        }

        /** Waits for the answer of the sale of [orderId] and takes it, or null when no sale of that order runs. */
        suspend fun await(orderId: Long): SaleRun? {
            if (!mutableRuns.value.containsKey(orderId)) return null
            val done = runs.first { it[orderId]?.outcome != null || !it.containsKey(orderId) }[orderId]
            return done?.let { take(orderId, it) }
        }

        /** True when a sale of [orderId] is being signed or its answer waits to be taken. */
        fun pending(orderId: Long): Boolean = mutableRuns.value.containsKey(orderId)

        private fun take(
            orderId: Long,
            run: SaleRun,
        ): SaleRun? {
            var taken: SaleRun? = null
            mutableRuns.update { current ->
                if (current[orderId] === run) {
                    taken = run
                    current - orderId
                } else {
                    current
                }
            }
            return taken
        }

        private suspend fun sign(request: SaleRequest): CheckoutResult =
            gateway.call { engine ->
                if (request.online) {
                    engine.webshopHandoverOrder(HandoverRequest(request.orderId, request.parts, request.delivery))
                } else {
                    engine.checkout(request.orderId, request.parts, request.delivery)
                }
            }

        /**
         * What a signed sale of [request] changes in the shared stores, with or without a checkout screen.
         *
         * The answer can come after a lock, a login and a new order, or while no order is on screen but the stores
         * serve another flow (an online order collected on the terminal, a copy or a refund in the reports): only
         * what belongs to this sale is cleared (review P34). The order store forgets the sold order while it still
         * holds it; the terminal payments of the sold order are dropped (the engine marked them used), those of
         * any other order stay; the delivery choice goes back to paper only while it is still the one this sale
         * sent, so the next customer starts from paper and nobody else's choice is lost.
         */
        private suspend fun settle(
            request: SaleRequest,
            result: CheckoutResult,
        ) {
            if (result.kitchenSlip == SlipOutcome.FAILED) {
                toasts.show(catalog.text("kitchen_slip_failed", settings.language.value), ToastVariant.Warning, SLIP_TOAST_MS)
            }
            // Signed: the parts taken before the last one are in the sale now, whoever looks.
            order.holdParts(request.orderId, emptyList())
            // The order leaves the store at once so it cannot be submitted twice; the done step reads from the answer.
            order.clearOrderIf(request.orderId)
            order.noteSale(request.takeaway, request.separately)
            eft.clearOrder(request.orderId)
            delivery.resetIf(request.delivery)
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
