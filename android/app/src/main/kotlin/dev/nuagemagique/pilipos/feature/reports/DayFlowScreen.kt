package dev.nuagemagique.pilipos.feature.reports

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.ui.components.NumPadKey
import dev.nuagemagique.pilipos.ui.components.PiliButton
import dev.nuagemagique.pilipos.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme

private val ActionHeight = 72.dp
private val ActionMinWidth = 220.dp
private val StepHeight = 56.dp

/** What the operator can do in "Ouvrir la journée" and "Fermer la journée". */
internal data class DayFlowCallbacks(
    val onOpen: () -> Unit = {},
    val onClose: () -> Unit = {},
    val onQuit: () -> Unit = {},
    val onBack: () -> Unit = {},
    /** Goes on; true when the step was dealt with, false when it is skipped. */
    val onNext: (done: Boolean) -> Unit = {},
    /** "Voir les tables" of the first step. */
    val onTables: () -> Unit = {},
    val onKey: (NumPadKey) -> Unit = {},
    val onEmptyDrawer: () -> Unit = {},
    val onSaveCount: () -> Unit = {},
    val onClockOut: (OnShift) -> Unit = {},
    /** The Z button of the day tab: the first tap arms it, the second one within 5 seconds signs it. */
    val onZ: () -> Unit = {},
)

/**
 * A guided flow of the day tab in place of the tabs, under the header (so the training banner stays in sight): the title
 * and the steps, the step on screen, then "Quitter", "Retour", what skips the step and its main action.
 * Test tags: `day_flow`, `day_flow_title`, `day_flow_step_<step>`, `day_flow_quit`, `day_flow_back`, `day_flow_skip`,
 * `day_flow_next`, `day_flow_save`, `day_flow_finish`, and those of the steps.
 */
@Composable
internal fun DayFlowContent(
    flow: DayFlow,
    day: DayState,
    callbacks: DayFlowCallbacks,
    modifier: Modifier = Modifier,
) {
    val d = PiliTheme.dimens
    val opening = flow.kind == DayFlowKind.OPEN
    Column(
        modifier
            .fillMaxSize()
            .background(PiliTheme.colors.bgPrimary)
            .padding(horizontal = d.spaceXl, vertical = d.spaceLg)
            .testTag("day_flow"),
        verticalArrangement = Arrangement.spacedBy(d.spaceLg),
    ) {
        Text(
            uiText(if (opening) R.string.ui_reports_day_open else R.string.ui_reports_day_close),
            style = PiliTheme.typography.title,
            color = PiliTheme.colors.textPrimary,
            modifier = Modifier.testTag("day_flow_title"),
        )
        if (!opening) StepBar(flow)
        Box(Modifier.weight(1f).fillMaxWidth()) {
            when (flow.step) {
                DayStep.ORDERS -> OrdersStep(day)
                DayStep.DRAWER -> DrawerStep(flow, callbacks)
                DayStep.STAFF -> StaffStep(flow, callbacks.onClockOut)
                DayStep.Z -> ZStep(flow, day)
            }
        }
        FlowActions(flow, day, callbacks)
    }
}

/** Where the closing stands: the step on screen is chosen, those dealt with carry a tick, the others are quiet. */
@Composable
private fun StepBar(flow: DayFlow) {
    val c = PiliTheme.colors
    val t = PiliTheme.typography
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm)) {
        DayStep.entries.forEach { step ->
            val current = step == flow.step
            val mark = if (step in flow.done) "✓" else "${step.ordinal + 1}"
            Box(
                Modifier
                    .weight(1f)
                    .height(StepHeight)
                    .background(if (current) c.selectedBg else c.bgSecondary, RoundedCornerShape(PiliTheme.dimens.radiusMd))
                    .semantics { selected = current }
                    .testTag("day_flow_step_" + step.name.lowercase()),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    "$mark  " + uiText(stepTitle(step)),
                    style = t.body.copy(fontWeight = t.weightBold),
                    color =
                        when {
                            current -> c.selectedFg
                            step in flow.done -> c.accentSuccess
                            else -> c.textSecondary
                        },
                    maxLines = 1,
                )
            }
        }
    }
}

private fun stepTitle(step: DayStep): Int =
    when (step) {
        DayStep.ORDERS -> R.string.ui_reports_day_step_orders
        DayStep.DRAWER -> R.string.ui_reports_day_step_drawer
        DayStep.STAFF -> R.string.ui_reports_day_step_staff
        DayStep.Z -> R.string.ui_reports_day_step_z
    }

@Composable
private fun FlowActions(
    flow: DayFlow,
    day: DayState,
    callbacks: DayFlowCallbacks,
) {
    val free = !flow.busy && !day.busy
    val closed = flow.zOutcome(day)?.generated == true
    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceMd),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (!closed) {
            Action(uiText(R.string.ui_reports_day_quit), "quit", callbacks.onQuit, PiliButtonVariant.Secondary, free)
            if (flow.kind == DayFlowKind.CLOSE && flow.step != DayStep.ORDERS) {
                Action(vueText("back"), "back", callbacks.onBack, PiliButtonVariant.Secondary, free)
            }
        }
        Spacer(Modifier.weight(1f))
        when (flow.step) {
            DayStep.ORDERS -> OrdersActions(day, callbacks, free)
            DayStep.DRAWER -> DrawerActions(flow, callbacks, free)
            DayStep.STAFF -> {
                val left = flow.onShift?.any { !it.self } ?: true
                NextAction(left, callbacks, free)
            }
            DayStep.Z ->
                if (closed) {
                    Action(uiText(R.string.ui_reports_day_finish), "finish", callbacks.onQuit, PiliButtonVariant.Primary, true)
                } else {
                    ZButton(day, callbacks.onZ)
                }
        }
    }
}

@Composable
private fun RowScope.OrdersActions(
    day: DayState,
    callbacks: DayFlowCallbacks,
    free: Boolean,
) {
    if (day.hasOpenOrders) {
        Action(uiText(R.string.ui_reports_day_tables), "tables", callbacks.onTables, PiliButtonVariant.Secondary, free)
    }
    NextAction(day.hasOpenOrders || day.unsettled.isNotEmpty(), callbacks, free)
}

@Composable
private fun RowScope.DrawerActions(
    flow: DayFlow,
    callbacks: DayFlowCallbacks,
    free: Boolean,
) {
    if (flow.drawer.signedCents != null) {
        NextAction(left = false, callbacks, free)
        return
    }
    if (flow.kind == DayFlowKind.CLOSE) {
        Action(uiText(R.string.ui_reports_day_skip), "skip", { callbacks.onNext(false) }, PiliButtonVariant.Outline, free)
    }
    val ready = free && flow.drawer.enteredCents != null
    Action(uiText(R.string.ui_reports_day_save_count), "save", callbacks.onSaveCount, PiliButtonVariant.Primary, ready)
}

/** "Continuer", or "Passer cette étape" while something is [left] to do: never a wall, only another word. */
@Composable
private fun NextAction(
    left: Boolean,
    callbacks: DayFlowCallbacks,
    free: Boolean,
) {
    if (left) {
        Action(uiText(R.string.ui_reports_day_skip), "skip", { callbacks.onNext(false) }, PiliButtonVariant.Outline, free)
    } else {
        Action(uiText(R.string.ui_reports_day_next), "next", { callbacks.onNext(true) }, PiliButtonVariant.Primary, free)
    }
}

@Composable
private fun Action(
    text: String,
    tag: String,
    onClick: () -> Unit,
    variant: PiliButtonVariant,
    enabled: Boolean,
) {
    PiliButton(
        onClick = onClick,
        variant = variant,
        enabled = enabled,
        modifier = Modifier.widthIn(min = ActionMinWidth).height(ActionHeight).testTag("day_flow_$tag"),
    ) {
        Text(text, style = PiliTheme.typography.body.copy(fontWeight = PiliTheme.typography.weightBold), textAlign = TextAlign.Center)
    }
}

/** The actions of the flows over [flows]; the orders and the Z are those of the day tab, in [reports]. */
internal fun dayFlowCallbacks(
    flows: DayFlowViewModel,
    reports: ReportsViewModel,
    onTables: () -> Unit,
): DayFlowCallbacks =
    DayFlowCallbacks(
        onOpen = flows::open,
        onClose = {
            // What is open may have changed since the tab was opened.
            reports.load()
            flows.close(reports.state.value.day.lastReport)
        },
        onQuit = flows::quit,
        onBack = flows::back,
        onNext = flows::next,
        onTables = onTables,
        onKey = flows::press,
        onEmptyDrawer = flows::emptyDrawer,
        onSaveCount = flows::saveCount,
        onClockOut = flows::clockOut,
        onZ = {
            // The tap that arms the button: the figures are those of this very moment when the second one signs.
            if (!reports.state.value.day.zArmed) flows.refreshFigures()
            reports.generateZ()
        },
    )
