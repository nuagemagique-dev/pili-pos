package dev.nuagemagique.pilipos.feature.reports

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.ui.format.formatCents
import dev.nuagemagique.pilipos.ui.format.formatEuro
import dev.nuagemagique.pilipos.ui.state.LocalTableLabeler
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.UnsettledCardPayment

// What the operator reads above the Z button: warnings only, the Z is never blocked.

/**
 * The card payments the terminal approved that no sale records yet, listed above the Z button. Only a warning: the Z
 * is never blocked, each payment is recorded with the sale of its order.
 */
@Composable
internal fun UnsettledWarning(unsettled: List<UnsettledCardPayment>) =
    ZWarning(
        tag = "report_z_unsettled",
        title = vueText("reports_z_unsettled"),
        lines = unsettled.map { "${it.paymentId}" to unsettledLine(it) },
        note = vueText("reports_z_unsettled_note"),
    )

/** The tables and takeaways still open, listed above the Z button (UX study 2026-12-22). Only a warning as well. */
@Composable
internal fun OpenOrdersWarning(day: DayState) {
    val tables =
        day.openTables.map {
            "table_${it.tableNumber}" to
                uiText(R.string.ui_reports_open_table, "table" to it.label, "amount" to formatEuro(it.totalCents))
        }
    val takeaways =
        day.openTakeaways.map {
            "order_${it.orderId}" to
                uiText(R.string.ui_reports_open_takeaway, "label" to it.label.orEmpty(), "amount" to formatEuro(it.totalCents))
        }
    ZWarning(
        tag = "report_z_open",
        title = uiText(R.string.ui_reports_open_title, "n" to tables.size + takeaways.size),
        lines = tables + takeaways,
        note = uiText(R.string.ui_reports_open_note),
    )
}

/** An amber panel above the Z button: a title, one line per thing ([lines]: the end of its test tag and its text), a note. */
@Composable
private fun ZWarning(
    tag: String,
    title: String,
    lines: List<Pair<String, String>>,
    note: String,
) {
    val c = PiliTheme.colors
    val shape = RoundedCornerShape(PiliTheme.dimens.radiusMd)
    Column(
        modifier =
            Modifier
                .fillMaxWidth()
                .background(c.bgSecondary, shape)
                .border(1.dp, c.accentWarning, shape)
                .padding(PiliTheme.dimens.spaceMd)
                .testTag(tag),
        verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceXs),
    ) {
        Text(
            text = title,
            style = PiliTheme.typography.body.copy(fontWeight = PiliTheme.typography.weightBold),
            color = c.accentWarning,
        )
        lines.forEach { (id, text) ->
            Text(
                text = "- $text",
                style = PiliTheme.typography.figure,
                color = c.textPrimary,
                modifier = Modifier.testTag("${tag}_$id"),
            )
        }
        Text(note, style = PiliTheme.typography.body, color = c.textSecondary)
    }
}

/** One payment of the warning: where it was taken, the amount and the card brand (`unsettledLine` of `ReportsView.vue`). */
@Composable
internal fun unsettledLine(payment: UnsettledCardPayment): String {
    val labeler = LocalTableLabeler.current
    val place = payment.tableNumber?.let { vueText("table") + " " + labeler.label(it) } ?: vueText("takeaway_badge")
    val brand = payment.brand?.let { " · $it" } ?: ""
    return vueText("reports_z_unsettled_item", "where" to place, "amount" to formatCents(payment.amountCents), "brand" to brand)
}
