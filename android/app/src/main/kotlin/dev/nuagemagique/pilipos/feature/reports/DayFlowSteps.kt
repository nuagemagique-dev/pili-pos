@file:Suppress("TooManyFunctions") // One composable per step of the day.

package dev.nuagemagique.pilipos.feature.reports

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.ui.components.NumPad
import dev.nuagemagique.pilipos.ui.components.PiliButton
import dev.nuagemagique.pilipos.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.ui.format.PosDateTime
import dev.nuagemagique.pilipos.ui.format.formatEuro
import dev.nuagemagique.pilipos.ui.text.sinceText
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.CashPosition
import uniffi.pos_ffi.OpenDay

private val PadColumnWidth = 420.dp
private val PersonHeight = 72.dp

/** The first step: the warnings of the Z, or the word that nothing is left open. Test tag: `day_flow_clear`. */
@Composable
internal fun OrdersStep(day: DayState) {
    StepColumn {
        if (day.hasOpenOrders) OpenOrdersWarning(day)
        if (day.unsettled.isNotEmpty()) UnsettledWarning(day.unsettled)
        if (!day.hasOpenOrders && day.unsettled.isEmpty()) {
            Note(uiText(R.string.ui_reports_day_clear), "day_flow_clear", PiliTheme.colors.accentSuccess)
        }
    }
}

/**
 * The count of the drawer: what should be there and why on the left, the pad on the right. The gap shows while the amount
 * is typed, before anything is signed. Test tags: `day_flow_expected`, `day_flow_counted`, `day_flow_gap`,
 * `day_flow_never_counted`, `day_flow_empty_drawer`, `day_flow_signed`, and the pad keys.
 */
@Composable
internal fun DrawerStep(
    flow: DayFlow,
    callbacks: DayFlowCallbacks,
) {
    val drawer = flow.drawer
    val d = PiliTheme.dimens
    Row(Modifier.fillMaxSize(), horizontalArrangement = Arrangement.spacedBy(d.spaceLg)) {
        Panel(Modifier.weight(1f)) {
            Expected(drawer.position)
            val counted = drawer.signedCents ?: drawer.enteredCents
            Figure(uiText(R.string.ui_reports_day_counted), counted?.let(::formatEuro) ?: "-", "day_flow_counted", strong = true)
            Gap(if (drawer.signedCents != null) drawer.signedGapCents else drawer.gapCents)
            if (drawer.signedCents != null) Note(vueText("cash_declared"), "day_flow_signed", PiliTheme.colors.accentSuccess)
        }
        if (drawer.signedCents == null) {
            Panel(Modifier.width(PadColumnWidth)) {
                Text(vueText("cash_declaration_hint"), style = PiliTheme.typography.body, color = PiliTheme.colors.textSecondary)
                Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
                    NumPad(
                        onKey = callbacks.onKey,
                        clearLabel = uiText(R.string.ui_common_numpad_clear),
                        backspaceLabel = uiText(R.string.ui_common_numpad_backspace),
                        enabled = !flow.busy,
                    )
                }
                PiliButton(
                    text = uiText(R.string.ui_reports_day_empty_drawer),
                    onClick = callbacks.onEmptyDrawer,
                    variant = if (drawer.empty) PiliButtonVariant.Selected else PiliButtonVariant.Secondary,
                    enabled = !flow.busy,
                    modifier = Modifier.fillMaxWidth().testTag("day_flow_empty_drawer"),
                )
            }
        }
    }
}

/** What the drawer should hold and what makes it; without a first count nothing can be expected, and it says so. */
@Composable
private fun Expected(position: CashPosition?) {
    val counted = position?.countedCents
    val expected = position?.expectedCents
    if (position == null) return
    if (counted == null || expected == null) {
        Note(uiText(R.string.ui_reports_day_never_counted), "day_flow_never_counted", PiliTheme.colors.textSecondary)
        return
    }
    val at = position.countedAt?.let { PosDateTime.formatTimestamp(it, PosDateTime::formatDayTime) }.orEmpty()
    Figure(uiText(R.string.ui_reports_day_last_count, "at" to at), formatEuro(counted), "day_flow_last_count")
    Figure(uiText(R.string.ui_reports_day_cash_sales), signedEuro(position.cashSalesCents), "day_flow_cash_sales")
    if (position.cashInCents != 0L) Figure(vueText("reports_dir_in"), signedEuro(position.cashInCents), "day_flow_cash_in")
    if (position.cashOutCents != 0L) Figure(vueText("reports_dir_out"), signedEuro(-position.cashOutCents), "day_flow_cash_out")
    Figure(uiText(R.string.ui_reports_day_expected), formatEuro(expected), "day_flow_expected", strong = true)
}

/** The gap between the count and what was expected; nothing while it is unknown. */
@Composable
private fun Gap(cents: Long?) {
    if (cents == null) return
    val color = if (cents == 0L) PiliTheme.colors.accentSuccess else PiliTheme.colors.accentWarning
    val text = if (cents == 0L) uiText(R.string.ui_reports_day_gap_none) else signedEuro(cents)
    Figure(uiText(R.string.ui_reports_day_gap), text, "day_flow_gap", strong = true, color = color)
}

/** An amount with its sign: `+12,00 €`, `-3,50 €`. */
private fun signedEuro(cents: Long): String = if (cents > 0L) "+" + formatEuro(cents) else formatEuro(cents)

/**
 * Who is still on shift, each with the clock-out a manager may register. The operator has no button: their own shift ends
 * with "Fin de service", after the Z. Test tags: `day_flow_person_<insz>`, `day_flow_out_<insz>`, `day_flow_staff_none`.
 */
@Composable
internal fun StaffStep(
    flow: DayFlow,
    onClockOut: (OnShift) -> Unit,
) {
    val people = flow.onShift ?: return
    StepColumn {
        if (people.none { !it.self }) {
            Note(uiText(R.string.ui_reports_day_staff_none), "day_flow_staff_none", PiliTheme.colors.accentSuccess)
        }
        if (people.isNotEmpty()) {
            Panel(Modifier.fillMaxWidth()) { people.forEach { Person(it, !flow.busy, onClockOut) } }
        }
    }
}

@Composable
private fun Person(
    person: OnShift,
    enabled: Boolean,
    onClockOut: (OnShift) -> Unit,
) {
    val t = PiliTheme.typography
    val time = sinceText(person.since)
    Row(
        Modifier.fillMaxWidth().heightIn(min = PersonHeight).testTag("day_flow_person_" + person.insz),
        horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceMd),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(person.name, style = t.body.copy(fontSize = t.sizeLg, fontWeight = t.weightBold), color = PiliTheme.colors.textPrimary)
            Text(vueText("settings_on_shift_since", "time" to time), style = t.body, color = PiliTheme.colors.textSecondary)
        }
        if (person.self) {
            Text(uiText(R.string.ui_reports_day_staff_self), style = t.body, color = PiliTheme.colors.textSecondary)
        } else {
            PiliButton(
                text = vueText("settings_presence_out"),
                onClick = { onClockOut(person) },
                variant = PiliButtonVariant.Secondary,
                enabled = enabled,
                modifier = Modifier.testTag("day_flow_out_" + person.insz),
            )
        }
    }
}

/**
 * The last step: the figures of the day, what the Z does, and its answer. The button is in the action bar.
 * Test tags: `day_flow_sales`, `day_flow_cash`, `day_flow_card`, `day_flow_other`, `day_flow_rounding`,
 * `day_flow_drawer`, those of the answer on the day tab.
 */
@Composable
internal fun ZStep(
    flow: DayFlow,
    day: DayState,
) {
    val outcome = flow.zOutcome(day)
    val drawer = flow.drawer
    StepColumn {
        outcome?.let { ReportResultPanel(it) }
        Panel(Modifier.fillMaxWidth()) {
            flow.figures?.let { DayFigures(it) }
            Figure(
                uiText(R.string.ui_reports_day_counted),
                drawer.signedCents?.let(::formatEuro) ?: uiText(R.string.ui_reports_day_not_counted),
                "day_flow_drawer",
            )
            if (drawer.signedCents != null) Gap(drawer.signedGapCents)
        }
        if (outcome?.generated != true) {
            if (day.hasOpenOrders) OpenOrdersWarning(day)
            if (day.unsettled.isNotEmpty()) UnsettledWarning(day.unsettled)
            Text(vueText("reports_z_explain"), style = PiliTheme.typography.body, color = PiliTheme.colors.textSecondary)
        }
    }
}

/** Sales, cash and card of the day; the rest only when there is some: sales and rounding make the three ways to pay. */
@Composable
private fun DayFigures(day: OpenDay) {
    Figure(uiText(R.string.ui_reports_day_sales), formatEuro(day.salesCents), "day_flow_sales", strong = true)
    Figure(vueText("method_cash"), formatEuro(day.cashCents), "day_flow_cash")
    Figure(vueText("method_card"), formatEuro(day.cardCents), "day_flow_card")
    if (day.otherCents != 0L) Figure(uiText(R.string.ui_reports_paid_other), formatEuro(day.otherCents), "day_flow_other")
    if (day.roundingCents != 0L) Figure(uiText(R.string.ui_reports_day_rounding), signedEuro(day.roundingCents), "day_flow_rounding")
}

@Composable
private fun StepColumn(content: @Composable () -> Unit) {
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceLg),
    ) { content() }
}

@Composable
private fun Note(
    text: String,
    tag: String,
    color: Color,
) {
    val t = PiliTheme.typography
    Text(text, style = t.body.copy(fontSize = t.sizeLg), color = color, modifier = Modifier.testTag(tag))
}

/** One amount with its name; [strong] for the ones to read first. */
@Composable
private fun Figure(
    name: String,
    value: String,
    tag: String,
    strong: Boolean = false,
    color: Color = PiliTheme.colors.textPrimary,
) {
    val t = PiliTheme.typography
    val size = if (strong) t.sizeXl else t.sizeLg
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Text(
            name,
            style = t.body.copy(fontSize = t.sizeLg),
            color = PiliTheme.colors.textSecondary,
            modifier = Modifier.weight(1f),
        )
        Text(
            value,
            style = t.figure.copy(fontSize = size, fontWeight = if (strong) t.weightBold else t.weightNormal),
            color = color,
            modifier = Modifier.testTag(tag),
        )
    }
}
