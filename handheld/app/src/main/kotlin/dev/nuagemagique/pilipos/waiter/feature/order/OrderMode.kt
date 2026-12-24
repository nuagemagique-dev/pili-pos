package dev.nuagemagique.pilipos.waiter.feature.order

import dev.nuagemagique.pilipos.waiter.core.DraftState
import dev.nuagemagique.pilipos.waiter.core.Provider
import dev.nuagemagique.pilipos.waiter.core.TableBusy
import dev.nuagemagique.pilipos.waiter.core.TableView

/** The frames of UX section 6. */
enum class OrderMode {
    /** Nothing sent, nothing to send. */
    EMPTY,

    /** O1: check, then send. */
    DRAFT,

    /** E1. */
    SENDING,

    /** E3: the till did not answer. */
    UNCONFIRMED,

    /** E4: on the till, not signed by the FDM. */
    PENDING,

    /** O2: everything is sent. */
    SENT,
}

fun orderModeOf(
    view: TableView,
    sending: Boolean,
): OrderMode =
    when {
        sending || view.draft.state == DraftState.SENDING -> OrderMode.SENDING
        view.draft.state == DraftState.UNCONFIRMED -> OrderMode.UNCONFIRMED
        view.draft.lines.isNotEmpty() -> OrderMode.DRAFT
        view.order == null || view.order?.lines.isNullOrEmpty() -> OrderMode.EMPTY
        view.order?.unregistered == true -> OrderMode.PENDING
        else -> OrderMode.SENT
    }

/** What this person may do with the table now. */
data class OrderRights(
    /** False while the till, a payment or the training mode holds the table. */
    val open: Boolean,
    /** The person may ask for a bill and charge. */
    val canCharge: Boolean,
    /** The till takes card payments from handhelds. */
    val cardPayments: Boolean,
) {
    val bill: Boolean get() = open && canCharge
    val pay: Boolean get() = bill && cardPayments
}

fun rightsOf(
    busy: TableBusy?,
    canCharge: Boolean,
    training: Boolean,
    provider: Provider?,
): OrderRights =
    OrderRights(
        open = busy == null && !training,
        canCharge = canCharge,
        // Not known yet: the till decides at the charge.
        cardPayments = provider != Provider.NONE,
    )
