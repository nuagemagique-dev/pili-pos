@file:Suppress("MatchingDeclarationName")

package dev.nuagemagique.pilipos.waiter.feature.payment

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Block
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.CreditCard
import androidx.compose.material.icons.outlined.PointOfSale
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.core.PaymentStep
import dev.nuagemagique.pilipos.waiter.i18n.Codes
import dev.nuagemagique.pilipos.waiter.i18n.errorText
import dev.nuagemagique.pilipos.waiter.i18n.txt
import dev.nuagemagique.pilipos.waiter.payment.PaymentFrame
import dev.nuagemagique.pilipos.waiter.payment.PaymentState
import dev.nuagemagique.pilipos.waiter.ui.components.BackPress
import dev.nuagemagique.pilipos.waiter.ui.components.BigAmount
import dev.nuagemagique.pilipos.waiter.ui.components.CenterState
import dev.nuagemagique.pilipos.waiter.ui.components.CenterText
import dev.nuagemagique.pilipos.waiter.ui.components.CenterTitle
import dev.nuagemagique.pilipos.waiter.ui.components.ErrorLine
import dev.nuagemagique.pilipos.waiter.ui.components.IconDisc
import dev.nuagemagique.pilipos.waiter.ui.components.Lead
import dev.nuagemagique.pilipos.waiter.ui.components.MainButton
import dev.nuagemagique.pilipos.waiter.ui.components.Screen
import dev.nuagemagique.pilipos.waiter.ui.components.Shell
import dev.nuagemagique.pilipos.waiter.ui.components.SideButton
import dev.nuagemagique.pilipos.waiter.ui.components.Spinner
import dev.nuagemagique.pilipos.waiter.ui.components.WaiterHeader
import dev.nuagemagique.pilipos.waiter.ui.components.WarnBox
import dev.nuagemagique.pilipos.waiter.ui.format.formatEuro
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme

/** What the payment screen can ask for. */
class PaymentActions(
    val onCharge: () -> Unit = {},
    val onRetry: () -> Unit = {},
    val onCheck: () -> Unit = {},
    val onClose: () -> Unit = {},
)

/** The payment of a table (C1 to C10). [loggedIn] false, after a restart, only shows and checks: nobody may charge. */
@Composable
fun PaymentScreen(
    shell: Shell,
    state: PaymentState,
    loggedIn: Boolean,
    actions: PaymentActions,
) {
    val frame = state.frame
    // Always on: from the charge to its result the back button and gesture do nothing.
    BackPress { if (frame.leavable) actions.onClose() }
    Screen(
        shell = shell,
        header = {
            WaiterHeader(
                txt(R.string.hh_table, state.request.label),
                subtitle = txt(R.string.hh_pay_title),
                lead = if (frame.leavable) Lead.BACK else Lead.NOTHING,
                onBack = actions.onClose,
                light = shell.light,
            )
        },
        footer = if (hasFooter(state)) ({ PaymentFooter(state, loggedIn, actions) }) else null,
    ) { CenterState { FrameContent(state) } }
}

private fun hasFooter(state: PaymentState): Boolean =
    when (state.frame) {
        PaymentFrame.CHECKING, PaymentFrame.IN_APP, PaymentFrame.RECOVERING, PaymentFrame.DONE -> false
        PaymentFrame.REPORTING -> state.canLeave
        else -> true
    }

@Composable
private fun FrameContent(state: PaymentState) {
    val amount = state.view?.amountCents ?: state.request.amountCents
    val colors = PiliTheme.colors
    when (state.frame) {
        PaymentFrame.CONFIRM -> Confirm(state)
        PaymentFrame.CHECKING -> {
            BigAmount(amount)
            Spinner()
            CenterTitle(txt(R.string.hh_pay_checking))
            CenterText(txt(R.string.hh_pay_checking_help), quiet = true)
        }
        PaymentFrame.IN_APP -> Running(amount, R.string.hh_pay_in_app_title, R.string.hh_pay_in_app)
        PaymentFrame.RECOVERING -> Running(amount, R.string.hh_pay_recovering_title, R.string.hh_pay_recovering)
        PaymentFrame.REPORTING -> Running(amount, R.string.hh_pay_reporting_title, R.string.hh_pay_reporting)
        PaymentFrame.WAITING, PaymentFrame.DONE -> {
            IconDisc(Icons.Outlined.CreditCard, colors.accentWarning)
            BigAmount(amount)
            CenterTitle(txt(R.string.hh_pay_waiting_title))
            CenterText(txt(R.string.hh_pay_waiting))
        }
        PaymentFrame.REMAINING -> Remaining(amount, (state.view?.step as? PaymentStep.Remaining)?.dueCents ?: 0L)
        PaymentFrame.REFUSED -> Refused(state, amount)
        PaymentFrame.UNKNOWN -> Unknown(state, amount)
        PaymentFrame.FINISH_AT_TILL -> {
            val conflict = state.view?.message?.takeIf { it.code == Codes.PAYMENT_CONFLICT }
            IconDisc(Icons.Outlined.PointOfSale, colors.accentWarning)
            CenterTitle(txt(R.string.hh_pay_finish_title))
            CenterText(if (conflict != null) txt(errorText(conflict)) else txt(R.string.hh_pay_finish, formatEuro(amount)))
        }
    }
}

@Composable
private fun Confirm(state: PaymentState) {
    CenterTitle(txt(R.string.hh_table, state.request.label))
    CenterText(txt(R.string.hh_pay_amount))
    BigAmount(state.request.amountCents)
    state.request.articles?.let { CenterText(txt(R.string.hh_pay_whole_table, it.toString())) }
    CenterText(txt(R.string.hh_pay_other_at_till), Modifier.padding(top = 24.dp), quiet = true)
}

@Composable
private fun Running(
    amount: Long,
    title: Int,
    text: Int,
) {
    Spinner()
    BigAmount(amount)
    CenterTitle(txt(title))
    CenterText(txt(text))
}

@Composable
private fun Remaining(
    paid: Long,
    due: Long,
) {
    CenterText(txt(R.string.hh_pay_remaining_title))
    BigAmount(due)
    CenterText(txt(R.string.hh_pay_remaining, formatEuro(paid)))
}

@Composable
private fun Refused(
    state: PaymentState,
    amount: Long,
) {
    val title =
        when (state.view?.step) {
            PaymentStep.Declined -> R.string.hh_pay_declined_title
            PaymentStep.Cancelled -> R.string.hh_pay_cancelled_title
            else -> R.string.hh_pay_not_charged_title
        }
    IconDisc(Icons.Outlined.Close, PiliTheme.colors.accentDanger)
    BigAmount(amount)
    CenterTitle(txt(title))
    state.view?.message?.let { CenterText(txt(errorText(it))) }
    CenterText(txt(R.string.hh_pay_not_charged))
}

@Composable
private fun Unknown(
    state: PaymentState,
    amount: Long,
) {
    val danger = PiliTheme.colors.accentDanger
    WarnBox(danger) {
        Icon(Icons.Outlined.Block, contentDescription = null, tint = danger, modifier = Modifier.size(56.dp))
        CenterTitle(txt(R.string.hh_pay_unknown_title), 30.sp, danger)
        CenterText(txt(R.string.hh_pay_unknown, formatEuro(amount)))
    }
    CenterText(txt(R.string.hh_pay_unknown_client))
    state.checkedAt?.let { CenterText(txt(R.string.hh_pay_checked_at, it), quiet = true) }
}

@Composable
private fun ColumnScope.PaymentFooter(
    state: PaymentState,
    loggedIn: Boolean,
    actions: PaymentActions,
) {
    val wide = Modifier.fillMaxWidth()
    state.error?.let { ErrorLine(txt(errorText(it))) }
    when (state.frame) {
        PaymentFrame.CONFIRM -> {
            // Offline: the same tap again asks for the same payment, closing gives it up.
            val offline = state.error?.code == Codes.OFFLINE || state.view != null
            if (!loggedIn) {
                SideButton(txt(R.string.hh_close), actions.onClose, wide.testTag("close"))
            } else if (offline) {
                CloseAnd(txt(R.string.hh_retry), actions.onCharge, actions.onClose, "charge")
            } else {
                val amount = formatEuro(state.request.amountCents)
                val canCharge = state.request.amountCents > 0L
                MainButton(txt(R.string.hh_pay_charge, amount), actions.onCharge, wide.testTag("charge"), canCharge)
            }
        }
        PaymentFrame.REMAINING -> {
            val due = (state.view?.step as? PaymentStep.Remaining)?.dueCents ?: 0L
            CloseAnd(txt(R.string.hh_pay_charge, formatEuro(due)).takeIf { loggedIn }, actions.onCharge, actions.onClose, "charge", 2f)
        }
        PaymentFrame.REFUSED -> CloseAnd(txt(R.string.hh_pay_retry).takeIf { loggedIn }, actions.onRetry, actions.onClose, "retry")
        PaymentFrame.UNKNOWN -> CloseAnd(txt(R.string.hh_pay_check), actions.onCheck, actions.onClose, "check")
        PaymentFrame.REPORTING, PaymentFrame.WAITING ->
            SideButton(txt(R.string.hh_pay_waiting_leave), actions.onClose, wide.testTag("close"))
        else -> SideButton(txt(R.string.hh_close), actions.onClose, wide.testTag("close"))
    }
}

/** Fermer, and the main action next to it when there is one. */
@Composable
private fun CloseAnd(
    main: String?,
    onMain: () -> Unit,
    onClose: () -> Unit,
    tag: String,
    weight: Float = 1f,
) {
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        SideButton(txt(R.string.hh_close), onClose, Modifier.weight(1f).testTag("close"), tall = main != null)
        if (main != null) MainButton(main, onMain, Modifier.weight(weight).testTag(tag))
    }
}
