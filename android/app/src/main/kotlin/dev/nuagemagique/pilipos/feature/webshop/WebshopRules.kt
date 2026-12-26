package dev.nuagemagique.pilipos.feature.webshop

import androidx.annotation.StringRes
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.ui.format.PosDateTime
import dev.nuagemagique.pilipos.ui.state.acceptedTime
import dev.nuagemagique.pilipos.ui.state.delayedTime
import dev.nuagemagique.pilipos.ui.state.restaurantDelivers
import uniffi.pos_ffi.Attention
import uniffi.pos_ffi.WebshopOption
import uniffi.pos_ffi.WebshopOrderItem
import uniffi.pos_ffi.WebshopOrderSummary
import java.time.Instant
import java.time.temporal.ChronoUnit

/** The column an order sits in (`Stage` of `WebshopOrdersView.vue`). */
internal enum class Stage { NEW, KITCHEN, READY, DONE }

/** The main button of a card, one per order status (`nextAction` of `WebshopOrdersView.vue`). */
internal enum class PrimaryAction(
    /** The Vue key of its caption. */
    val labelKey: String,
    /**
     * Needs the cashier rights (engine `Access::Cashier`): accept, collect, complete, close. On screen "Serveur" is the
     * role `cashier` and "Apprenti" the role `waiter`; an Apprenti sees these buttons disabled (UX audit L6).
     */
    val needsCashier: Boolean,
) {
    /** A signed order HubRise cancelled: refund it (managers only). */
    REFUND("webshop_action_refund", true),

    /** An unpaid order cancelled after its P: close it. */
    CLOSE_CANCELLED("webshop_action_close_cancelled", true),

    /** A new order: accept it (the engine signs it). */
    ACCEPT("webshop_action_accept", true),

    /** An accepted order: the kitchen starts. */
    PREPARE("webshop_action_prepare", false),

    /** An order in preparation: it is ready. */
    READY("webshop_action_ready", false),

    /** The restaurant's own delivery leaves. */
    OUT_FOR_DELIVERY("webshop_action_out_for_delivery", false),

    /** An unpaid order is handed over against cash. */
    COLLECT_CASH("webshop_action_collect_cash", true),

    /** A prepaid order is handed over. */
    COMPLETE("webshop_action_complete", true),
}

/**
 * Why an online order is refused (UX audit O1), picked in the confirmation. It gates the red button and goes to
 * pili-api as its [code] ("other" sends none), as `rejectOrder` of `stores/webshopOrders.ts`.
 */
internal enum class RejectReason(
    /** The Vue key of its chip. */
    val labelKey: String,
    /** What pili-api receives, null for none. */
    val code: String?,
) {
    OUT_OF_STOCK("webshop_reject_reason_out_of_stock", "out_of_stock"),
    TOO_BUSY("webshop_reject_reason_too_busy", "too_busy"),
    CLOSED("webshop_reject_reason_closed", "closed"),
    OTHER("webshop_reject_reason_other", null),
}

/** Why an accepted order is cancelled; [code] goes to pili-api, null for none. */
internal enum class CancelReason(
    /** The Vue key of its chip, or null for [labelRes]. */
    val labelKey: String?,
    /** The Android text of its chip, or null for [labelKey]. */
    @StringRes val labelRes: Int?,
    /** What the engine receives, null for none. */
    val code: String?,
) {
    OUT_OF_STOCK("webshop_reject_reason_out_of_stock", null, "out_of_stock"),
    TOO_BUSY("webshop_reject_reason_too_busy", null, "too_busy"),
    CLOSED("webshop_reject_reason_closed", null, "closed"),
    CUSTOMER(null, R.string.ui_webshop_cancel_by_customer, "customer_request"),
    OTHER("webshop_reject_reason_other", null, null),
}

/** How an order is paid, once known ("Payee" / "A encaisser"). */
internal enum class PaymentBadge(
    /** The Vue key of its caption. */
    val labelKey: String,
) {
    PAID("webshop_badge_prepaid"),
    DUE("webshop_badge_unpaid"),
}

/** Why an order needs a check. */
internal data class ReviewReason(
    /** The Vue key of its text. */
    val key: String,
    /** What it is about (the reference of a product, the name of a charge), when the engine says so. */
    val subject: String? = null,
)

/** The one time that matters for the stage of a card, shown top right. */
internal sealed interface KeyTime {
    /** A new order waits since [minutes]; [late] after the alarm delay. */
    data class Waiting(
        val minutes: Long,
        val late: Boolean,
    ) : KeyTime

    /** The kitchen target time, already formatted, and where the card stands against it. */
    data class ReadyAt(
        val time: String,
        val pace: Pace? = null,
    ) : KeyTime

    /** The time the order was promised for, already formatted, once it is ready. */
    data class Ready(
        val time: String,
        val pace: Pace? = null,
    ) : KeyTime

    /** The order left for delivery. */
    data object InDelivery : KeyTime

    /** A finished order; [labelKey] is the Vue key of its outcome. */
    data class Finished(
        val labelKey: String,
    ) : KeyTime
}

/** An order with more items than this is folded on its card. */
internal const val ITEMS_BEFORE_FOLD = 6

/** The items a folded card still shows; the ones with a note come on top. */
internal const val ITEMS_WHEN_FOLDED = 5

/** An order nobody answered for this long raises the alarm: platforms cancel orders left unanswered. */
internal const val ALARM_MINUTES = 5L

/** On a platform: Just Eat and Deliveroo give up on an order after 3 minutes. */
internal const val PLATFORM_ALARM_MINUTES = 2L

/** A kitchen or ready card turns amber this long before its promised time. */
internal const val SOON_MINUTES = 5L

/** Where a card in hand stands against its promised time; it colours the edge of the card. */
internal sealed interface Pace {
    /** More than [SOON_MINUTES] left. */
    data object OnTime : Pace

    /** [SOON_MINUTES] or less left. */
    data object Soon : Pace

    /** The promised time is past since [minutes]. */
    data class Late(
        val minutes: Long,
    ) : Pace
}

/** One time offered beside "Accepter". */
internal data class AcceptChoice(
    /** The minutes the engine offers. */
    val minutes: Long,
    /** The time it promises, already formatted. */
    val clock: String,
)

/** Whom to call about an order. */
internal data class OrderPhone(
    val number: String,
    /** The platform whose support answers, or null for the customer. */
    val support: String?,
    /** The code the support asks for. */
    val code: String?,
)

/** What "Annuler" does on an accepted order. */
internal enum class CancelOffer {
    /** A manager cancels it here. */
    HERE,

    /** The platform takes no cancellation from the POS: only its support cancels. */
    BY_PHONE,
}

/**
 * The rules of the online orders board, ported from the script of `ui/src/views/WebshopOrdersView.vue`. Pure: no
 * state and no engine call. The fiscal rules live in the engine; this only reads the state it reports to decide
 * which column an order sits in and which buttons it shows.
 */
@Suppress("TooManyFunctions") // One function per rule of the Vue script, each tested on its own.
internal object WebshopRules {
    private const val STATUS_NEW = "new"
    private const val STATUS_RECEIVED = "received"
    private const val STATUS_ACCEPTED = "accepted"
    private const val STATUS_IN_PREPARATION = "in_preparation"
    private const val STATUS_AWAITING_COLLECTION = "awaiting_collection"
    private const val STATUS_IN_DELIVERY = "in_delivery"
    private const val STATUS_COMPLETED = "completed"
    private const val STATUS_REJECTED = "rejected"
    private const val STATUS_CANCELLED = "cancelled"

    private const val FISCAL_PENDING = "pending"
    private const val FISCAL_SIGNED_N = "signed_n"
    private const val FISCAL_SIGNED_P = "signed_p"
    private const val FISCAL_REFUND_PENDING = "refund_pending"
    private const val FISCAL_CANCEL_PENDING = "cancel_pending"
    private const val FISCAL_REFUNDED = "refunded"
    private const val FISCAL_CLOSED = "closed"
    private const val FISCAL_VOIDED = "voided"
    private const val FISCAL_REJECTED = "rejected"

    private const val RESOLUTION_OK = "ok"
    private const val SECONDS_PER_MINUTE = 60L
    private const val SERVICE_DELIVERY = "delivery"

    /** The HubRise status of [order]; a missing one counts as new. */
    fun statusOf(order: WebshopOrderSummary): String = order.hubriseStatus ?: STATUS_NEW

    /** The fiscal state of [order], `pending` before acceptance. */
    fun fiscalOf(order: WebshopOrderSummary): String = order.webshop?.fiscalState ?: FISCAL_PENDING

    /**
     * The column of [order]. A signed order HubRise cancelled waits for staff where they look first; refunded and
     * closed ones are done; a status nobody knows is surfaced in the first column rather than hidden.
     */
    fun stageOf(order: WebshopOrderSummary): Stage {
        val byFiscal =
            when (fiscalOf(order)) {
                FISCAL_REFUND_PENDING, FISCAL_CANCEL_PENDING -> Stage.NEW
                FISCAL_REFUNDED, FISCAL_CLOSED, FISCAL_VOIDED, FISCAL_REJECTED -> Stage.DONE
                else -> null
            }
        return byFiscal ?: byStatus(statusOf(order))
    }

    private fun byStatus(status: String): Stage =
        when (status) {
            STATUS_ACCEPTED, STATUS_IN_PREPARATION -> Stage.KITCHEN
            STATUS_AWAITING_COLLECTION, STATUS_IN_DELIVERY -> Stage.READY
            STATUS_COMPLETED, STATUS_REJECTED, STATUS_CANCELLED -> Stage.DONE
            else -> Stage.NEW
        }

    /**
     * [orders] grouped by column, the one to handle first on top: the longest waiting among the new ones, the earliest
     * promised time in the kitchen and among the ready ones (without a time last, then by age), the latest among the
     * finished ones. An unreadable date comes last.
     */
    fun byStage(orders: List<WebshopOrderSummary>): Map<Stage, List<WebshopOrderSummary>> {
        val grouped = orders.groupBy(::stageOf)
        return Stage.entries.associateWith { grouped[it].orEmpty().sortedWith(orderIn(it)) }
    }

    private fun orderIn(stage: Stage): Comparator<WebshopOrderSummary> {
        val oldest = compareBy(nullsLast<Instant>()) { order: WebshopOrderSummary -> PosDateTime.parseTimestamp(order.createdAt) }
        val newest =
            compareBy(nullsLast(reverseOrder<Instant>())) { order: WebshopOrderSummary -> PosDateTime.parseTimestamp(order.createdAt) }
        val promised =
            compareBy(nullsLast<Instant>()) { order: WebshopOrderSummary -> order.confirmedTime?.let(PosDateTime::parseTimestamp) }
        return when (stage) {
            Stage.NEW -> oldest
            Stage.KITCHEN, Stage.READY -> promised.then(oldest)
            Stage.DONE -> newest
        }
    }

    /**
     * True when a card that was on the board under [before] is at another place, or has another main button, under
     * [after]: a finger on its way may now land on another button. An order that arrives below the others moves none,
     * and the finished ones have no button.
     */
    fun cardsMoved(
        before: List<WebshopOrderSummary>,
        after: List<WebshopOrderSummary>,
    ): Boolean {
        val old = byStage(before)
        val new = byStage(after)
        return (Stage.entries - Stage.DONE).any { stage ->
            val was = old.getValue(stage).map(::buttonsOf)
            new.getValue(stage).map(::buttonsOf).take(was.size) != was
        }
    }

    private fun buttonsOf(order: WebshopOrderSummary) = Triple(order.id, statusOf(order), fiscalOf(order))

    /**
     * The name of [option] in [language]: in Chinese the one the menu has, else the text of the order. The engine finds
     * the option by its key, never by its text. The name alone does not say that the option was removed.
     */
    fun optionName(
        option: WebshopOption,
        language: AppLanguage,
    ): String = option.nameZh?.takeIf { language == AppLanguage.ZH && it.isNotBlank() } ?: option.name

    /**
     * The items [order]'s card shows, with their place in the order: all of them, or when the order is long and not
     * [expanded] the first [ITEMS_WHEN_FOLDED] and every later one with a customer note or a removed
     * option, which are never hidden.
     */
    fun visibleItems(
        order: WebshopOrderSummary,
        expanded: Boolean,
    ): List<IndexedValue<WebshopOrderItem>> {
        val all = order.items.withIndex().toList()
        if (expanded || all.size <= ITEMS_BEFORE_FOLD) return all
        return all.filter { (index, item) ->
            index < ITEMS_WHEN_FOLDED || !item.customerNotes.isNullOrBlank() || item.options.any { it.removed }
        }
    }

    /** True when [order]'s card has items to fold away. */
    fun canFold(order: WebshopOrderSummary): Boolean = visibleItems(order, expanded = false).size < order.items.size

    /** Signed, then cancelled: it waits for its refund or its closing. */
    fun waitsForSettling(order: WebshopOrderSummary): Boolean =
        fiscalOf(order) == FISCAL_REFUND_PENDING || fiscalOf(order) == FISCAL_CANCEL_PENDING

    /** Waiting for its money: registered (P), not sold yet. */
    fun isUnpaid(order: WebshopOrderSummary): Boolean = fiscalOf(order) == FISCAL_SIGNED_P

    /** An order the engine could not match with the menu: never signed, only refused or matched again. */
    fun needsReview(order: WebshopOrderSummary): Boolean = fiscalOf(order) == FISCAL_PENDING && order.webshop?.resolution != RESOLUTION_OK

    /** Card payment, offered next to cash when collecting. */
    fun canCollectByCard(order: WebshopOrderSummary): Boolean = isUnpaid(order) && stageOf(order) == Stage.READY

    /**
     * True when [order] shows a button the operator may not use: accept, reject, collect, complete or close need the
     * cashier rights ([canTakePayment]). The card then says "Réservé au serveur ou au gérant" and shows them disabled.
     */
    fun cashierNoteNeeded(
        order: WebshopOrderSummary,
        isManager: Boolean,
        canTakePayment: Boolean,
    ): Boolean =
        !canTakePayment &&
            (canReject(order) || canCollectByCard(order) || nextAction(order, isManager)?.needsCashier == true)

    /** Refusing is only possible before the order is signed. */
    fun canReject(order: WebshopOrderSummary): Boolean = fiscalOf(order) == FISCAL_PENDING && isNew(statusOf(order))

    /** True when the source of [order] still hears of another time (`delay_choices`, the engine's rule by source). */
    fun canDelay(order: WebshopOrderSummary): Boolean = order.delayChoices.isNotEmpty()

    /** What "Annuler" does on [order], or null when there is nothing to cancel here. */
    fun cancelOffer(order: WebshopOrderSummary): CancelOffer? =
        when {
            order.canCancel -> CancelOffer.HERE
            canReprint(order) && isPlatform(order) -> CancelOffer.BY_PHONE
            else -> null
        }

    /** The name of the platform [order] comes from, as staff know it. */
    fun sourceName(order: WebshopOrderSummary): String =
        (OrderChannel.of(order.source) as? OrderChannel.Platform)?.logo?.label ?: order.source

    /** Whom to call about [order]: a platform gives the number of its support, never the customer's. */
    fun phone(order: WebshopOrderSummary): OrderPhone? {
        val number = order.customerPhone?.takeIf { it.isNotBlank() } ?: return null
        return if (isPlatform(order)) {
            OrderPhone(number, support = sourceName(order), code = order.phoneAccessCode?.takeIf { it.isNotBlank() })
        } else {
            OrderPhone(number, support = null, code = null)
        }
    }

    /** The extras of [order] in [language], else in French. */
    fun extras(
        order: WebshopOrderSummary,
        language: AppLanguage,
    ): List<String> =
        order.extras.map { extra ->
            when (language) {
                AppLanguage.ZH -> extra.nameZh
                AppLanguage.EN -> extra.nameEn
                else -> extra.name
            }.ifBlank { extra.name }
        }

    /** Where [order] stands against its promised time while it is in the kitchen or waits to be collected, else null. */
    fun pace(
        order: WebshopOrderSummary,
        now: Instant,
    ): Pace? {
        val inHand = canReprint(order) && statusOf(order) != STATUS_IN_DELIVERY
        val at = order.confirmedTime?.takeIf { inHand }?.let(PosDateTime::parseTimestamp) ?: return null
        val left = ChronoUnit.SECONDS.between(now, at)
        return when {
            left <= -SECONDS_PER_MINUTE -> Pace.Late(-left / SECONDS_PER_MINUTE)
            left <= SOON_MINUTES * SECONDS_PER_MINUTE -> Pace.Soon
            else -> Pace.OnTime
        }
    }

    /**
     * The times beside "Accepter" at [now], as `HH:mm`: the day, when it is another one, is on the button. Empty when the
     * source takes no other time than its own.
     */
    fun acceptChoices(
        order: WebshopOrderSummary,
        now: Instant,
    ): List<AcceptChoice> =
        order.acceptChoices?.minutes.orEmpty().mapNotNull { minutes ->
            PosDateTime.parseTimestamp(acceptedTime(order, minutes, now))?.let { AcceptChoice(minutes, PosDateTime.formatTime(it)) }
        }

    /** True when [order] is accepted with the time its source set: it takes no other one. */
    fun hasFixedTime(order: WebshopOrderSummary): Boolean = order.acceptChoices == null && order.confirmedTime != null

    /** When the platform gives up on [order], or null when it does not say. */
    fun answerBy(order: WebshopOrderSummary): Instant? = order.answerBy?.let(PosDateTime::parseTimestamp)

    private fun isPlatform(order: WebshopOrderSummary): Boolean = order.webshop?.channelKind == "platform"

    /** Reprints once the order is taken and not finished yet. */
    fun canReprint(order: WebshopOrderSummary): Boolean = stageOf(order).let { it == Stage.KITCHEN || it == Stage.READY }

    private fun isNew(status: String): Boolean = status == STATUS_NEW || status == STATUS_RECEIVED

    /**
     * The main button of [order], or null when it has none (no HubRise id, an order to check, a refund without a
     * manager, a finished order). [isManager] is whether the logged-in operator is an administrator.
     */
    fun nextAction(
        order: WebshopOrderSummary,
        isManager: Boolean,
    ): PrimaryAction? {
        if (order.hubriseOrderId == null) return null
        return when (fiscalOf(order)) {
            FISCAL_REFUND_PENDING -> PrimaryAction.REFUND.takeIf { isManager }
            FISCAL_CANCEL_PENDING -> PrimaryAction.CLOSE_CANCELLED
            else -> byHubriseStatus(order)
        }
    }

    private fun byHubriseStatus(order: WebshopOrderSummary): PrimaryAction? =
        when (statusOf(order)) {
            STATUS_NEW, STATUS_RECEIVED -> PrimaryAction.ACCEPT.takeUnless { needsReview(order) }
            STATUS_ACCEPTED -> PrimaryAction.PREPARE
            STATUS_IN_PREPARATION -> PrimaryAction.READY
            STATUS_AWAITING_COLLECTION ->
                if (restaurantDelivers(order)) PrimaryAction.OUT_FOR_DELIVERY else finishAction(order)
            STATUS_IN_DELIVERY -> finishAction(order)
            else -> null
        }

    /** Handing over: an unpaid order is collected (its sale N), a prepaid one completed. */
    private fun finishAction(order: WebshopOrderSummary): PrimaryAction =
        if (isUnpaid(order)) PrimaryAction.COLLECT_CASH else PrimaryAction.COMPLETE

    /** "Payee" / "A encaisser", once the payment is known. */
    fun paymentBadge(order: WebshopOrderSummary): PaymentBadge? {
        val mode = order.webshop?.paymentMode
        return when {
            fiscalOf(order) == FISCAL_SIGNED_N || mode == "prepaid" -> PaymentBadge.PAID
            mode == "unpaid" -> PaymentBadge.DUE
            else -> null
        }
    }

    /** The Vue key of the banner of a signed order HubRise cancelled, or null. */
    fun cancelledBannerKey(
        order: WebshopOrderSummary,
        isManager: Boolean,
    ): String? =
        when (fiscalOf(order)) {
            FISCAL_REFUND_PENDING -> if (isManager) "webshop_cancelled_refund" else "webshop_manager_needed"
            FISCAL_CANCEL_PENDING -> "webshop_cancelled_close"
            else -> null
        }

    /** True when the order changed after its sale was signed (the signed sale stands). */
    fun changedAfterSigning(order: WebshopOrderSummary): Boolean =
        fiscalOf(order) != FISCAL_PENDING && order.webshop?.attention.orEmpty().any { it is Attention.ChangedAfterSigning }

    /** The reasons an order needs a check, without doubles; one generic reason when the engine gave none. */
    fun reviewReasons(order: WebshopOrderSummary): List<ReviewReason> =
        order.webshop
            ?.attention
            .orEmpty()
            .map { ReviewReason("webshop_attention_" + attentionCode(it), attentionSubject(it)?.trim()?.ifEmpty { null }) }
            .distinct()
            .ifEmpty { listOf(ReviewReason("webshop_attention_unknown_product")) }

    /** What [attention] is about, as the engine names it, or null when it is about the whole order. */
    @Suppress("CyclomaticComplexMethod") // One branch per variant of the engine's Attention.
    private fun attentionSubject(attention: Attention): String? =
        when (attention) {
            is Attention.UnknownChannel -> attention.channel
            is Attention.ItemWithoutRef -> attention.name
            is Attention.UnknownProduct -> attention.skuRef
            is Attention.UnknownOption -> listOf(attention.optionRef, attention.skuRef).filter { it.isNotBlank() }.joinToString(" · ")
            is Attention.UnknownCharge -> attention.chargeRef
            is Attention.FractionalQuantity -> attention.skuRef
            is Attention.SoldByWeight -> attention.skuRef
            is Attention.BadPrice -> attention.at
            is Attention.VatMismatch -> attention.at
            is Attention.Discount -> attention.name
            Attention.MissingServiceType, Attention.NoItems, Attention.ChangedAfterSigning -> null
            is Attention.TotalMismatch, is Attention.PaymentUnclear -> null
        }

    /** The code of an attention (`attention.code` of the Vue records), which names the key of its text. */
    @Suppress("CyclomaticComplexMethod") // One branch per variant of the engine's Attention.
    fun attentionCode(attention: Attention): String =
        when (attention) {
            is Attention.UnknownChannel -> "unknown_channel"
            Attention.MissingServiceType -> "missing_service_type"
            Attention.NoItems -> "no_items"
            is Attention.ItemWithoutRef -> "item_without_ref"
            is Attention.UnknownProduct -> "unknown_product"
            is Attention.UnknownOption -> "unknown_option"
            is Attention.UnknownCharge -> "unknown_charge"
            is Attention.FractionalQuantity -> "fractional_quantity"
            is Attention.SoldByWeight -> "sold_by_weight"
            is Attention.BadPrice -> "bad_price"
            is Attention.VatMismatch -> "vat_mismatch"
            is Attention.Discount -> "discount"
            is Attention.TotalMismatch -> "total_mismatch"
            is Attention.PaymentUnclear -> "payment_unclear"
            Attention.ChangedAfterSigning -> "changed_after_signing"
        }

    /** The Vue key naming the service of [order], or null when it is not known. */
    fun serviceLabelKey(order: WebshopOrderSummary): String? =
        when (order.serviceType) {
            SERVICE_DELIVERY -> "webshop_service_delivery"
            "collection" -> "webshop_service_collection"
            "eat_in" -> "webshop_service_eat_in"
            else -> null
        }

    /**
     * The full delivery address of a delivery order, when it has one: the restaurant's driver decides from the
     * distance whether to accept. A platform only sends it for the orders the restaurant delivers itself.
     */
    fun deliveryAddress(order: WebshopOrderSummary): String? {
        if (order.serviceType != SERVICE_DELIVERY) return null
        val street = listOfNotNull(order.customerAddress1, order.customerAddress2).filter { it.isNotBlank() }.joinToString(" ").trim()
        val city = listOfNotNull(order.customerPostalCode, order.customerCity).filter { it.isNotBlank() }.joinToString(" ").trim()
        return listOf(street, city).filter { it.isNotEmpty() }.joinToString(", ").ifEmpty { null }
    }

    /** Whole minutes since the order was created, or null when its time does not parse. */
    fun waitingMinutes(
        order: WebshopOrderSummary,
        now: Instant,
    ): Long? = PosDateTime.parseTimestamp(order.createdAt)?.let { ChronoUnit.MINUTES.between(it, now).coerceAtLeast(0L) }

    /** True for an unanswered new order that waited for [ALARM_MINUTES] or more, [PLATFORM_ALARM_MINUTES] on a platform. */
    fun isLate(
        order: WebshopOrderSummary,
        now: Instant,
    ): Boolean {
        val limit = if (isPlatform(order)) PLATFORM_ALARM_MINUTES else ALARM_MINUTES
        return fiscalOf(order) == FISCAL_PENDING && isNew(statusOf(order)) && (waitingMinutes(order, now) ?: 0L) >= limit
    }

    /** The Vue key of the outcome of a finished order. */
    fun doneLabelKey(order: WebshopOrderSummary): String =
        when {
            fiscalOf(order) == FISCAL_REFUNDED -> "webshop_status_refunded"
            statusOf(order) == STATUS_REJECTED -> "webshop_status_rejected"
            statusOf(order) == STATUS_CANCELLED -> "webshop_status_cancelled"
            else -> "webshop_status_completed"
        }

    /** `#4821`: the number the customer and the driver give, never our own id; null when the order has none. */
    fun orderNumber(order: WebshopOrderSummary): String? = order.orderNumber?.takeIf { it.isNotBlank() }?.let { "#" + it.removePrefix("#") }

    /** The time asked for, on an order not answered yet; with its day when that is not today. */
    fun requestedTime(
        order: WebshopOrderSummary,
        now: Instant,
    ): String? {
        val at = order.requestedTime?.takeIf { stageOf(order) == Stage.NEW }?.let(PosDateTime::parseTimestamp) ?: return null
        return clock(at, now)
    }

    /** [at] as `HH:mm`, with its day when that is not the day of [now]. */
    fun clock(
        at: Instant,
        now: Instant,
    ): String {
        val today = PosDateTime.formatDate(at) == PosDateTime.formatDate(now)
        return if (today) PosDateTime.formatTime(at) else PosDateTime.formatDayTime(at)
    }

    /** The time promised to the customer so far, or null when the order has none. */
    fun confirmedClock(
        order: WebshopOrderSummary,
        now: Instant,
    ): String? = order.confirmedTime?.let(PosDateTime::parseTimestamp)?.let { clock(it, now) }

    /**
     * The time "Accepter" promises when it is tapped at [now] with the choice [minutes] (null: the proposed one): the one
     * [acceptedTime] sends. Null when it does not parse.
     */
    fun acceptClock(
        order: WebshopOrderSummary,
        now: Instant,
        minutes: Long? = null,
    ): String? = PosDateTime.parseTimestamp(acceptedTime(order, minutes, now))?.let { clock(it, now) }

    /** The time a delay of [minutes] tapped at [now] promises: the one [delayedTime] sends. */
    fun delayClock(
        order: WebshopOrderSummary,
        minutes: Long,
        now: Instant,
    ): String = clock(delayedTime(order.confirmedTime, minutes, now), now)

    /**
     * The one time that matters for the stage of [order]: age for new orders, the target time in the kitchen, the
     * ready time once ready, the outcome when finished. Null when there is nothing to show.
     */
    fun keyTime(
        order: WebshopOrderSummary,
        now: Instant,
    ): KeyTime? =
        when (stageOf(order)) {
            Stage.NEW -> waitingMinutes(order, now)?.let { KeyTime.Waiting(it, isLate(order, now)) }
            Stage.KITCHEN -> confirmedClock(order, now)?.let { KeyTime.ReadyAt(it, pace(order, now)) }
            Stage.READY ->
                if (statusOf(order) == STATUS_IN_DELIVERY) {
                    KeyTime.InDelivery
                } else {
                    confirmedClock(order, now)?.let { KeyTime.Ready(it, pace(order, now)) }
                }
            Stage.DONE -> KeyTime.Finished(doneLabelKey(order))
        }
}
