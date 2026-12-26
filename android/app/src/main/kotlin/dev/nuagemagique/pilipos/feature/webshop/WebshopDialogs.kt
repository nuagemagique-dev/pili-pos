package dev.nuagemagique.pilipos.feature.webshop

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.ui.components.PiliButton
import dev.nuagemagique.pilipos.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.ui.components.PiliDialog
import dev.nuagemagique.pilipos.ui.format.formatEuro
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.WebshopOrderSummary
import java.time.Instant

private const val REJECT_PER_ROW = 2
private val DialogWidth = 760.dp
private val ChoiceButtonHeight = 96.dp
private val DelayTimeSize = 28.sp

/**
 * The dialogs of the board, drawn in the overlay of the scaffold so they sit inside the window above the header
 * (PD214): the refusal with its reason, the refund by the manager, the minutes of a delay and the ticket to print again. Each one shows
 * the order it is about (tags `webshop_dialog_channel`, `_number`, `_customer`, `_total`). A dialog whose order left the list is
 * not drawn. Test tags: `confirm_ok`, `confirm_cancel` (the refusal and the refund), `webshop_delay_current`,
 * `webshop_delay_<minutes>`, `webshop_delay_cancel`, `webshop_reprint_kitchen`, `webshop_reprint_customer`,
 * `webshop_reprint_cancel`.
 */
@Composable
internal fun WebshopDialogs(
    state: WebshopUiState,
    callbacks: WebshopCallbacks,
) {
    val dialog = state.dialog ?: return
    val order = state.orders.firstOrNull { it.id == dialog.orderId } ?: return
    when (dialog) {
        is WebshopDialog.RejectConfirm -> RejectDialog(order, dialog.reason, callbacks)
        is WebshopDialog.RefundConfirm -> RefundDialog(order, state.operator, callbacks)
        is WebshopDialog.Delay -> DelayDialog(order, state.now, callbacks)
        is WebshopDialog.Reprint -> ReprintDialog(order, callbacks)
    }
}

/** The order a dialog is about, under its title. */
@Composable
private fun DialogOrder(order: WebshopOrderSummary) {
    Column(verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm)) {
        ChannelMark(order.source, Modifier.testTag("webshop_dialog_channel"))
        OrderIdentity(order, "webshop_dialog")
    }
}

@Composable
private fun DialogText(
    text: String,
    modifier: Modifier = Modifier,
    color: Color = PiliTheme.colors.textSecondary,
) {
    Text(text, style = PiliTheme.typography.body.copy(fontSize = PiliTheme.typography.sizePrice), color = color, modifier = modifier)
}

/** "Retour" and the red button of a step that cannot be undone. */
@Composable
private fun ConfirmButtons(
    confirmText: String,
    enabled: Boolean,
    onConfirm: () -> Unit,
    onCancel: () -> Unit,
) {
    WebshopButton(vueText("back"), onCancel, Modifier.testTag("confirm_cancel"))
    WebshopButton(confirmText, onConfirm, Modifier.testTag("confirm_ok"), PiliButtonVariant.Danger, enabled)
}

/**
 * "Refuser" (UX audit O1): the reasons as buttons (a tap picks one, a second tap picks another) and the red button,
 * enabled once a reason is picked. The reason goes to pili-api as its code. Test tags:
 * `webshop_reject_reason_<out_of_stock|too_busy|closed|other>` and those of the confirmation (`confirm_ok`,
 * `confirm_cancel`).
 */
@Composable
private fun RejectDialog(
    order: WebshopOrderSummary,
    picked: RejectReason?,
    callbacks: WebshopCallbacks,
) {
    val d = PiliTheme.dimens
    PiliDialog(
        title = vueText("webshop_reject_title"),
        onDismissRequest = callbacks.onDismissDialog,
        maxWidth = DialogWidth,
        actions = {
            ConfirmButtons(vueText("webshop_reject_confirm"), picked != null, callbacks.onConfirmReject, callbacks.onDismissDialog)
        },
    ) {
        DialogOrder(order)
        DialogText(vueText("webshop_reject_message"))
        DialogText(vueText("webshop_reject_reason_label"), color = PiliTheme.colors.textPrimary)
        Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(d.spaceSm)) {
            RejectReason.entries.chunked(REJECT_PER_ROW).forEach { row ->
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(d.spaceSm)) {
                    row.forEach { reason ->
                        WebshopButton(
                            text = vueText(reason.labelKey),
                            onClick = { callbacks.onPickRejectReason(reason) },
                            variant = if (reason == picked) PiliButtonVariant.Selected else PiliButtonVariant.Secondary,
                            modifier = Modifier.weight(1f).testTag("webshop_reject_reason_${reason.name.lowercase()}"),
                        )
                    }
                }
            }
        }
    }
}

/** "Rembourser": the engine's amount and the manager the refund is recorded for. */
@Composable
private fun RefundDialog(
    order: WebshopOrderSummary,
    operator: String,
    callbacks: WebshopCallbacks,
) {
    PiliDialog(
        title = vueText("webshop_action_refund"),
        onDismissRequest = callbacks.onDismissDialog,
        maxWidth = DialogWidth,
        actions = { ConfirmButtons(vueText("refund_confirm"), true, callbacks.onConfirmRefund, callbacks.onDismissDialog) },
    ) {
        DialogOrder(order)
        DialogText(uiText(R.string.ui_webshop_refund_message, "amount" to formatEuro(order.totalCents), "name" to operator))
    }
}

/** The minutes to push the promised time forward by, each with the time it gives (+60 is two taps on +30). */
@Composable
private fun DelayDialog(
    order: WebshopOrderSummary,
    now: Instant,
    callbacks: WebshopCallbacks,
) {
    PiliDialog(
        title = vueText("webshop_delay_label"),
        onDismissRequest = callbacks.onDismissDialog,
        maxWidth = DialogWidth,
        actions = { WebshopButton(vueText("back"), callbacks.onDismissDialog, Modifier.testTag("webshop_delay_cancel")) },
    ) {
        DialogOrder(order)
        WebshopRules.confirmedClock(order, now)?.let {
            DialogText(
                text = vueText("webshop_delay_current", "time" to it),
                color = PiliTheme.colors.textPrimary,
                modifier = Modifier.testTag("webshop_delay_current"),
            )
        }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm)) {
            DELAY_CHOICES.forEach { minutes ->
                DelayButton(
                    minutes = minutes,
                    time = WebshopRules.delayClock(order, minutes, now),
                    onClick = { callbacks.onDelayMinutes(minutes) },
                    modifier = Modifier.weight(1f).testTag("webshop_delay_$minutes"),
                )
            }
        }
    }
}

@Composable
private fun DelayButton(
    minutes: Int,
    time: String,
    onClick: () -> Unit,
    modifier: Modifier,
) {
    val t = PiliTheme.typography
    PiliButton(onClick = onClick, variant = PiliButtonVariant.Secondary, modifier = modifier.heightIn(min = ChoiceButtonHeight)) {
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Text(
                text = uiText(R.string.ui_webshop_delay_minutes, "minutes" to minutes),
                style = t.body.copy(fontSize = t.sizeLg, fontWeight = t.weightBold),
                color = LocalContentColor.current,
            )
            Text(time, style = t.price.copy(fontSize = DelayTimeSize), color = LocalContentColor.current)
        }
    }
}

/**
 * "Réimprimer": the kitchen ticket or the customer ticket. A dialog and not a row on the card: on a card at the bottom of
 * a column the row opened out of sight (OL-D16).
 */
@Composable
private fun ReprintDialog(
    order: WebshopOrderSummary,
    callbacks: WebshopCallbacks,
) {
    PiliDialog(
        title = vueText("webshop_action_reprint"),
        onDismissRequest = callbacks.onDismissDialog,
        maxWidth = DialogWidth,
        actions = { WebshopButton(vueText("back"), callbacks.onDismissDialog, Modifier.testTag("webshop_reprint_cancel")) },
    ) {
        DialogOrder(order)
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm)) {
            val choice = Modifier.weight(1f).heightIn(min = ChoiceButtonHeight)
            WebshopButton(vueText("webshop_action_print_kitchen"), callbacks.onPrintKitchen, choice.testTag("webshop_reprint_kitchen"))
            WebshopButton(vueText("webshop_action_print_customer"), callbacks.onPrintCustomer, choice.testTag("webshop_reprint_customer"))
        }
    }
}
