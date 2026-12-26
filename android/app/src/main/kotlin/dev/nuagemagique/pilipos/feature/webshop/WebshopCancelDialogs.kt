package dev.nuagemagique.pilipos.feature.webshop

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.ui.components.PiliDialog
import dev.nuagemagique.pilipos.ui.components.PinDialog
import dev.nuagemagique.pilipos.ui.components.PinMode
import dev.nuagemagique.pilipos.ui.components.PinPadTexts
import dev.nuagemagique.pilipos.ui.format.formatEuro
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.WebshopOrderSummary

/**
 * "Annuler" an accepted order: what happens to the customer's money, the reason, then the PIN of the manager
 * ([CancelPinDialog]). Test tags: `webshop_cancel_reason_<out_of_stock|too_busy|closed|customer|other>` and those of the
 * confirmation.
 */
@Composable
internal fun CancelDialog(
    order: WebshopOrderSummary,
    picked: CancelReason?,
    callbacks: WebshopCallbacks,
) {
    PiliDialog(
        title = uiText(R.string.ui_webshop_cancel_title),
        onDismissRequest = callbacks.onDismissDialog,
        maxWidth = DialogWidth,
        actions = {
            val confirm = uiText(R.string.ui_webshop_cancel_confirm)
            ConfirmButtons(confirm, picked != null, callbacks.onConfirmCancel, callbacks.onDismissDialog)
        },
    ) {
        DialogOrder(order)
        DialogText(
            if (WebshopRules.isUnpaid(order)) {
                uiText(R.string.ui_webshop_cancel_unpaid)
            } else {
                uiText(R.string.ui_webshop_cancel_paid, "amount" to formatEuro(order.totalCents))
            },
        )
        DialogText(uiText(R.string.ui_webshop_cancel_reason), color = PiliTheme.colors.textPrimary)
        ReasonChips(CancelReason.entries, picked, { cancelReasonText(it) }, callbacks.onPickCancelReason, "webshop_cancel_reason")
    }
}

@Composable
private fun cancelReasonText(reason: CancelReason): String =
    reason.labelKey?.let { vueText(it) } ?: reason.labelRes?.let { uiText(it) }.orEmpty()

/** The PIN of the logged-in manager, which cancels the order. Test tag: `webshop_cancel_pin`. */
@Composable
internal fun CancelPinDialog(
    operator: String,
    callbacks: WebshopCallbacks,
) {
    PinDialog(
        mode = PinMode.Verify,
        texts =
            PinPadTexts(
                title = uiText(R.string.ui_webshop_cancel_confirm),
                hint = operator + "\n" + uiText(R.string.ui_webshop_cancel_pin),
                enterPrompt = vueText("pin_enter"),
                confirmPrompt = vueText("pin_confirm"),
                mismatch = vueText("pin_mismatch"),
                cancel = vueText("back"),
                clearLabel = uiText(R.string.ui_common_numpad_clear),
                backspaceLabel = uiText(R.string.ui_common_numpad_backspace),
            ),
        onSubmit = callbacks.onCancelPin,
        describeError = callbacks.describeError,
        onDone = callbacks.onCancelDone,
        onCancel = callbacks.onDismissDialog,
        modifier = Modifier.testTag("webshop_cancel_pin"),
    )
}

/** Deliveroo and Takeaway.com take no cancellation from the POS: the support to call, with its code. */
@Composable
internal fun CancelByPhoneDialog(
    order: WebshopOrderSummary,
    callbacks: WebshopCallbacks,
) {
    val source = WebshopRules.sourceName(order)
    PiliDialog(
        title = uiText(R.string.ui_webshop_cancel_call_title),
        onDismissRequest = callbacks.onDismissDialog,
        maxWidth = DialogWidth,
        actions = { WebshopButton(vueText("back"), callbacks.onDismissDialog, Modifier.testTag("webshop_cancel_call_close")) },
    ) {
        DialogOrder(order)
        DialogText(uiText(R.string.ui_webshop_cancel_call, "source" to source))
        val phone = WebshopRules.phone(order)
        if (phone == null) {
            DialogText(uiText(R.string.ui_webshop_cancel_no_phone, "source" to source), Modifier.testTag("webshop_cancel_no_phone"))
        } else {
            OrderPhoneText(phone, Modifier.testTag("webshop_cancel_phone"))
        }
    }
}
