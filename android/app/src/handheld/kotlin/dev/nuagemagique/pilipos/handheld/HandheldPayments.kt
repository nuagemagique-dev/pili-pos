package dev.nuagemagique.pilipos.handheld

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.feature.settings.ActionButton
import dev.nuagemagique.pilipos.feature.settings.Hairline
import dev.nuagemagique.pilipos.feature.settings.Panel
import dev.nuagemagique.pilipos.feature.settings.PanelText
import dev.nuagemagique.pilipos.feature.settings.PanelTitle
import dev.nuagemagique.pilipos.ui.format.PosDateTime
import dev.nuagemagique.pilipos.ui.format.formatEuro
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.HandheldPayment
import uniffi.pos_ffi.HandheldPaymentState
import java.time.Instant

/**
 * The payments of the handhelds a person has to look at; nothing when there is none. Test tags: `handheld_payments`,
 * `handheld_payment_<id>`, `handheld_resolve_<id>`, `handheld_refunded_<id>`, `handheld_resolved`.
 */
@Composable
internal fun PaymentsPanel(
    state: HandheldUiState,
    callbacks: HandheldCallbacks,
) {
    if (state.payments.isEmpty() && state.resolved == null) return
    val waiting = state.payments.any { it.state != HandheldPaymentState.IN_PROGRESS }
    Panel(
        Modifier.testTag("handheld_payments"),
        borderColor = if (waiting) PiliTheme.colors.accentWarning else PiliTheme.colors.border,
    ) {
        PanelTitle(uiText(R.string.hht_open_title))
        state.resolved?.let {
            PanelText(hhtText(it.text, it.table), Modifier.testTag("handheld_resolved"), PiliTheme.colors.accentSuccess)
        }
        state.payments.forEach { payment -> PaymentRow(payment, state.now, callbacks.onResolving) }
    }
}

@Composable
private fun PaymentRow(
    payment: HandheldPayment,
    now: Instant,
    onResolving: (HandheldResolving) -> Unit,
) {
    val colors = PiliTheme.colors
    val typography = PiliTheme.typography
    Column(Modifier.testTag("handheld_payment_${payment.paymentId}")) {
        Row(
            Modifier.fillMaxWidth().padding(vertical = PiliTheme.dimens.spaceSm),
            horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceMd),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Text(
                    hhtText(R.string.hht_open_table, payment.tableLabel, formatEuro(payment.amountCents)),
                    style = typography.body.copy(fontWeight = typography.weightBold, fontSize = typography.sizeLg),
                    color = colors.textPrimary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                PanelText(hhtText(R.string.hht_open_who, payment.userName, payment.deviceName, paymentTime(payment, now)))
                PanelText(
                    uiText(sentenceOf(payment.state)),
                    color = if (payment.state == HandheldPaymentState.IN_PROGRESS) colors.textSecondary else colors.accentWarning,
                )
            }
            when (payment.state) {
                HandheldPaymentState.UNKNOWN ->
                    ActionButton(
                        uiText(R.string.hht_open_resolve),
                        { onResolving(HandheldResolving.Asking(payment)) },
                        Modifier.testTag("handheld_resolve_${payment.paymentId}"),
                    )
                HandheldPaymentState.CONFLICT ->
                    ActionButton(
                        uiText(R.string.hht_open_refunded),
                        { onResolving(HandheldResolving.Pin(payment, HandheldOutcome.Refunded)) },
                        Modifier.testTag("handheld_refunded_${payment.paymentId}"),
                    )
                HandheldPaymentState.IN_PROGRESS, HandheldPaymentState.APPROVED_UNSOLD -> Unit
            }
        }
        Hairline()
    }
}

@StringRes
private fun sentenceOf(state: HandheldPaymentState): Int =
    when (state) {
        HandheldPaymentState.IN_PROGRESS -> R.string.hht_open_in_progress
        HandheldPaymentState.UNKNOWN -> R.string.hht_open_unknown
        HandheldPaymentState.APPROVED_UNSOLD -> R.string.hht_open_approved
        HandheldPaymentState.CONFLICT -> R.string.hht_open_conflict
    }

/** When [payment] was started: the time, with the day when it was not today. */
internal fun paymentTime(
    payment: HandheldPayment,
    now: Instant,
): String {
    val at = PosDateTime.parseTimestamp(payment.createdAt) ?: return payment.createdAt
    return if (PosDateTime.formatDate(at) == PosDateTime.formatDate(now)) PosDateTime.formatTime(at) else PosDateTime.formatDayTime(at)
}
