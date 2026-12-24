package dev.nuagemagique.pilipos.waiter.payment

import dev.nuagemagique.pilipos.waiter.core.ErrorView
import dev.nuagemagique.pilipos.waiter.core.PaymentStep
import dev.nuagemagique.pilipos.waiter.core.PaymentView

/** What the person is about to charge: the whole table. */
data class ChargeRequest(
    val table: Int,
    val label: String,
    val orderId: Long,
    val amountCents: Long,
    /** Null when it is not known any more, after a restart. */
    val articles: Int?,
)

/** The payment screen; none of it is money decided here, the core gives every amount. */
data class PaymentState(
    val request: ChargeRequest,
    /** Null until the core has written the payment down. */
    val view: PaymentView? = null,
    /** From the tap on Encaisser until the payment app is open. */
    val checking: Boolean = false,
    /** The payment app is asked what became of a charge. */
    val recovering: Boolean = false,
    val error: ErrorView? = null,
    /** The result has been on its way for a while: serving may go on. */
    val canLeave: Boolean = false,
    /** Time of the last check that brought nothing, as text. */
    val checkedAt: String? = null,
) {
    val frame: PaymentFrame get() = frameOf(this)
}

/** The frames of UX section 8. */
enum class PaymentFrame {
    CONFIRM,
    CHECKING,
    IN_APP,
    RECOVERING,
    REPORTING,
    WAITING,
    REMAINING,
    REFUSED,
    UNKNOWN,
    FINISH_AT_TILL,

    /** Paid: the ticket screen takes over. */
    DONE,

    ;

    /** Back may leave this frame. From the charge to its result nothing does (UX section 1, rule 4). */
    val leavable: Boolean get() = this == CONFIRM
}

@Suppress("CyclomaticComplexMethod") // One line per step of the core.
private fun frameOf(state: PaymentState): PaymentFrame {
    val step = state.view?.step
    return when {
        state.recovering -> PaymentFrame.RECOVERING
        state.checking -> PaymentFrame.CHECKING
        else ->
            when (step) {
                // Ready without a launch under way: nothing was opened, so the person decides again.
                null, PaymentStep.Requested, PaymentStep.ReadyToLaunch -> PaymentFrame.CONFIRM
                // An error here leaves the result unknown: the frame that checks and never charges.
                PaymentStep.InPaymentApp -> if (state.error == null) PaymentFrame.IN_APP else PaymentFrame.UNKNOWN
                PaymentStep.NeedsRecovery -> if (state.error == null) PaymentFrame.RECOVERING else PaymentFrame.UNKNOWN
                is PaymentStep.Reporting -> PaymentFrame.REPORTING
                PaymentStep.WaitingForSale -> PaymentFrame.WAITING
                PaymentStep.Signed -> PaymentFrame.DONE
                is PaymentStep.Remaining -> PaymentFrame.REMAINING
                PaymentStep.Declined, PaymentStep.Cancelled, PaymentStep.NotCharged -> PaymentFrame.REFUSED
                PaymentStep.Unknown -> PaymentFrame.UNKNOWN
                PaymentStep.FinishAtTill -> PaymentFrame.FINISH_AT_TILL
            }
    }
}
