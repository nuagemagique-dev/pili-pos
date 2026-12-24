package dev.nuagemagique.pilipos.waiter.feature.order

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.core.TableView
import dev.nuagemagique.pilipos.waiter.data.articles
import dev.nuagemagique.pilipos.waiter.i18n.errorText
import dev.nuagemagique.pilipos.waiter.i18n.txt
import dev.nuagemagique.pilipos.waiter.ui.components.ButtonText
import dev.nuagemagique.pilipos.waiter.ui.components.ErrorLine
import dev.nuagemagique.pilipos.waiter.ui.components.MainButton
import dev.nuagemagique.pilipos.waiter.ui.components.MainButtonHeight
import dev.nuagemagique.pilipos.waiter.ui.components.PiliButton
import dev.nuagemagique.pilipos.waiter.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.waiter.ui.components.SideButton
import dev.nuagemagique.pilipos.waiter.ui.components.Spinner
import dev.nuagemagique.pilipos.waiter.ui.format.formatEuro
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme

/** The total and the buttons of the order screen. */
@Composable
internal fun OrderFooter(
    view: TableView,
    ui: OrderUi,
    rights: OrderRights,
    actions: OrderActions,
) {
    val mode = orderModeOf(view, ui.desk.sending)
    ui.desk.error?.let { ErrorLine(txt(errorText(it))) }
    when (mode) {
        OrderMode.EMPTY -> MainButton(txt(R.string.hh_order_add), actions.onAdd, Modifier.fillMaxWidth().testTag("add"), rights.open)
        OrderMode.DRAFT, OrderMode.SENDING -> DraftFooter(view, mode == OrderMode.SENDING, rights, actions)
        OrderMode.UNCONFIRMED -> {
            SideButton(
                txt(R.string.hh_send_unlock),
                actions.onUnlock,
                Modifier.fillMaxWidth().testTag("unlock"),
                PiliButtonVariant.Ghost,
            )
            MainButton(txt(R.string.hh_send_resend), actions.onSend, Modifier.fillMaxWidth().testTag("send"))
        }
        OrderMode.PENDING -> {
            view.order?.let { AmountRow(txt(R.string.hh_order_total), it.totalCents) }
            MainButton(txt(R.string.hh_send_resend), actions.onSend, Modifier.fillMaxWidth().testTag("send"), rights.open)
        }
        OrderMode.SENT -> SentFooter(view, rights, actions)
    }
}

@Composable
private fun DraftFooter(
    view: TableView,
    sending: Boolean,
    rights: OrderRights,
    actions: OrderActions,
) {
    // The core gives an estimate of the draft only: no sum with what is on the till is made here.
    if (view.draft.lines.isNotEmpty()) AmountRow(txt(R.string.hh_order_estimate), view.draft.estimateCents)
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        SideButton(
            txt(R.string.hh_order_add),
            actions.onAdd,
            Modifier.width(104.dp).testTag("add"),
            enabled = rights.open && !sending,
            tall = true,
        )
        if (sending) {
            PiliButton(
                onClick = {},
                modifier = Modifier.weight(1f).height(MainButtonHeight).testTag("sending"),
                variant = PiliButtonVariant.Secondary,
                enabled = true,
            ) {
                Spinner(22.dp, 3.dp)
                ButtonText(txt(R.string.hh_send_working), 17.sp)
            }
        } else {
            val send = txt(R.string.hh_order_send, view.draft.articles.toString())
            MainButton(send, actions.onSend, Modifier.weight(1f).testTag("send"), rights.open)
        }
    }
}

@Composable
private fun SentFooter(
    view: TableView,
    rights: OrderRights,
    actions: OrderActions,
) {
    val order = view.order ?: return
    AmountRow(txt(R.string.hh_order_total), order.totalCents)
    if (order.paidCents > 0L) {
        AmountRow(txt(R.string.hh_order_card_paid), order.paidCents, 18.sp)
        AmountRow(txt(R.string.hh_order_due), order.dueCents)
    }
    // Paying is the next step only for who may charge by card here; else adding is.
    val paying = rights.canCharge && rights.cardPayments
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        if (rights.canCharge) {
            SideButton(txt(R.string.hh_order_add), actions.onAdd, Modifier.weight(1f).testTag("add"), enabled = rights.open)
        }
        SideButton(txt(R.string.hh_order_pre_bill), actions.onBill, Modifier.weight(1f).testTag("bill"), enabled = rights.bill)
        if (!rights.canCharge) PayOff(Modifier.weight(1f))
    }
    when {
        paying && rights.open -> MainButton(txt(R.string.hh_order_pay), actions.onPay, Modifier.fillMaxWidth().testTag("pay"))
        rights.canCharge -> PayOff(Modifier.fillMaxWidth())
        else -> {
            Hint(txt(R.string.hh_reserved_role))
            MainButton(txt(R.string.hh_order_add), actions.onAdd, Modifier.fillMaxWidth().testTag("add"), rights.open)
        }
    }
    if (rights.canCharge && !rights.cardPayments) Hint(txt(R.string.hh_order_payments_off))
}

/** Payer, outlined and off. */
@Composable
private fun PayOff(modifier: Modifier) =
    SideButton(txt(R.string.hh_order_pay), {}, modifier.testTag("pay"), PiliButtonVariant.Outline, enabled = false)

@Composable
private fun Hint(text: String) {
    Text(
        text,
        modifier = Modifier.fillMaxWidth(),
        style = PiliTheme.typography.body.copy(fontSize = 15.sp, lineHeight = 20.sp),
        color = PiliTheme.colors.textSecondary,
        textAlign = TextAlign.Center,
    )
}

/** A label and an amount of the till. */
@Composable
internal fun AmountRow(
    label: String,
    cents: Long,
    size: TextUnit = 26.sp,
) {
    val type = PiliTheme.typography
    Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween, Alignment.CenterVertically) {
        Text(label, style = type.body.copy(fontWeight = type.weightBold), color = PiliTheme.colors.textPrimary)
        Text(formatEuro(cents), style = type.price.copy(fontSize = size), color = PiliTheme.colors.textPrimary, maxLines = 1)
    }
}
