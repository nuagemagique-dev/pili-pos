package dev.nuagemagique.pilipos.feature.webshop

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.ui.components.PiliDialog
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import kotlinx.coroutines.delay
import uniffi.pos_ffi.WebshopOrderSummary
import java.time.Instant
import java.time.temporal.ChronoUnit

private const val TICK_MS = 1_000L
private const val SECONDS_PER_MINUTE = 60L

/** Under this many seconds left the countdown turns red. */
private const val HURRY_SECONDS = 60L
private val AlertWidth = 860.dp
private val CountdownSize = 28.sp
private val AcceptSize = 28.sp

/** What the operator can do on the alert. */
internal data class OnlineAlertCallbacks(
    val onPickMinutes: (Long) -> Unit = {},
    val onAccept: () -> Unit = {},
    val onReject: () -> Unit = {},
    val onPickReason: (RejectReason) -> Unit = {},
    val onConfirmReject: () -> Unit = {},
    val onKeepOrder: () -> Unit = {},
    val onLater: () -> Unit = {},
    /** Opens the board: an order that does not match the menu is handled there. */
    val onSeeBoard: () -> Unit = {},
)

/** The alert of [model] over a staff screen, nothing while it is closed; its countdown runs only while it shows. */
@Composable
internal fun OnlineAlertHost(
    model: OnlineAlertModel,
    onSeeBoard: () -> Unit,
) {
    val state by model.state.collectAsState()
    val open = state.order != null
    LaunchedEffect(model, open) {
        while (open) {
            model.tick()
            delay(TICK_MS)
        }
    }
    if (!open) return
    BackHandler(onBack = if (state.refusing) model::keepOrder else model::later)
    OnlineAlert(
        state = state,
        callbacks =
            OnlineAlertCallbacks(
                onPickMinutes = model::pickMinutes,
                onAccept = model::accept,
                onReject = model::askReject,
                onPickReason = model::pickReason,
                onConfirmReject = model::reject,
                onKeepOrder = model::keepOrder,
                onLater = model::later,
                onSeeBoard = {
                    model.later()
                    onSeeBoard()
                },
            ),
    )
}

/**
 * "Nouvelle commande en ligne": where it comes from, whose it is, how long is left to answer, what is ordered, the times
 * to promise, and the answer. A tap beside it does nothing: a new order is answered or put aside, never lost.
 * Test tags: `online_alert`, `online_alert_more`, `online_alert_countdown`, `online_alert_minutes_<minutes>`,
 * `online_alert_accept`, `online_alert_reject`, `online_alert_later`, `online_alert_see`, `online_alert_cashier_only`,
 * `online_alert_time_fixed`, and the parts of a card under `online_alert_order`.
 */
@Composable
internal fun OnlineAlert(
    state: OnlineAlertState,
    callbacks: OnlineAlertCallbacks,
) {
    val order = state.order ?: return
    if (state.refusing) {
        RejectDialog(order, state.reason, callbacks.onPickReason, callbacks.onConfirmReject, callbacks.onKeepOrder)
        return
    }
    PiliDialog(
        title = uiText(R.string.ui_online_alert_title),
        onDismissRequest = null,
        maxWidth = AlertWidth,
        modifier = Modifier.testTag("online_alert").semantics { liveRegion = LiveRegionMode.Assertive },
        actions = { AlertButtons(state, order, callbacks) },
    ) {
        AlertHead(state, order)
        OrderIdentity(order, ORDER_TAG)
        CardChips(order, state.now, ORDER_TAG)
        // A long order scrolls: the buttons never leave the screen.
        Column(
            modifier = Modifier.fillMaxWidth().weight(1f, fill = false).verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm),
        ) {
            AlertDetails(order)
        }
        if (WebshopRules.needsReview(order)) {
            AlertNote(vueText("webshop_review_title"), PiliTheme.colors.accentDanger, "online_alert_review")
        } else {
            AcceptTimes(order, state.now, state.minutes, callbacks.onPickMinutes, "online_alert_minutes", ALERT_TIMES_PER_ROW)
            if (WebshopRules.hasFixedTime(order)) {
                val note = uiText(R.string.ui_online_times_fixed, "source" to WebshopRules.sourceName(order))
                AlertNote(note, PiliTheme.colors.textSecondary, "online_alert_time_fixed")
            }
        }
        if (!state.canTakePayment) {
            AlertNote(vueText("webshop_cashier_only"), PiliTheme.colors.textSecondary, "online_alert_cashier_only")
        }
    }
}

private const val ORDER_TAG = "online_alert_order"

@Composable
private fun AlertNote(
    text: String,
    color: Color,
    tag: String,
) {
    val t = PiliTheme.typography
    Text(text, style = t.body.copy(fontSize = t.sizePrice, fontWeight = t.weightBold), color = color, modifier = Modifier.testTag(tag))
}

/** The channel, the time left to answer and the orders behind this one. */
@Composable
private fun AlertHead(
    state: OnlineAlertState,
    order: WebshopOrderSummary,
) {
    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceMd, Alignment.Start),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        ChannelMark(order.source, Modifier.testTag("${ORDER_TAG}_channel"))
        Countdown(order, state.now, Modifier.weight(1f))
        if (state.more > 0) {
            AlertNote(uiText(R.string.ui_online_alert_more, "count" to state.more), PiliTheme.colors.accentWarning, "online_alert_more")
        }
    }
}

/** "Répondez avant 12:33 · 2:10" when the platform has a deadline, else how long the order waits. */
@Composable
private fun Countdown(
    order: WebshopOrderSummary,
    now: Instant,
    modifier: Modifier,
) {
    val c = PiliTheme.colors
    val t = PiliTheme.typography
    val deadline = WebshopRules.answerBy(order)
    val left = deadline?.let { ChronoUnit.SECONDS.between(now, it) }
    val text =
        when {
            deadline == null || left == null -> vueText("webshop_time_ago", "n" to (WebshopRules.waitingMinutes(order, now) ?: 0L))
            left <= 0 -> uiText(R.string.ui_online_alert_expired, "time" to WebshopRules.clock(deadline, now))
            else ->
                uiText(R.string.ui_online_alert_answer, "time" to WebshopRules.clock(deadline, now), "left" to minutesAndSeconds(left))
        }
    val hurry = if (left == null) WebshopRules.isLate(order, now) else left < HURRY_SECONDS
    Text(
        text = text,
        style = t.body.copy(fontSize = CountdownSize, fontWeight = t.weightBold),
        color = if (hurry) c.accentDanger else c.accentWarning,
        modifier = modifier.testTag("online_alert_countdown"),
    )
}

/** 130 seconds as "2:10". */
internal fun minutesAndSeconds(seconds: Long): String =
    "${seconds / SECONDS_PER_MINUTE}:${(seconds % SECONDS_PER_MINUTE).toString().padStart(2, '0')}"

/** What is ordered, where it goes and what the customer wrote. */
@Composable
private fun AlertDetails(order: WebshopOrderSummary) {
    WebshopRules.deliveryAddress(order)?.let {
        AlertNote(it, PiliTheme.colors.textPrimary, "${ORDER_TAG}_address")
    }
    CardItems(order, {}, ORDER_TAG)
    OrderExtras(order, ORDER_TAG)
    order.customerNotes?.takeIf { it.isNotBlank() }?.let {
        AlertNote("“$it”", PiliTheme.colors.accentWarning, "${ORDER_TAG}_notes")
    }
}

/** Refuser far from Accepter, "Plus tard" between them; an order to check opens the board instead of being accepted. */
@Composable
private fun RowScope.AlertButtons(
    state: OnlineAlertState,
    order: WebshopOrderSummary,
    callbacks: OnlineAlertCallbacks,
) {
    val may = state.canTakePayment && !state.busy
    WebshopButton(
        text = vueText("webshop_action_reject"),
        onClick = callbacks.onReject,
        variant = PiliButtonVariant.DangerOutline,
        enabled = may,
        modifier = Modifier.testTag("online_alert_reject"),
    )
    WebshopButton(
        text = uiText(R.string.ui_online_alert_later),
        onClick = callbacks.onLater,
        enabled = !state.busy,
        modifier = Modifier.testTag("online_alert_later"),
    )
    if (WebshopRules.needsReview(order)) {
        WebshopButton(
            text = uiText(R.string.ui_online_alert_see),
            onClick = callbacks.onSeeBoard,
            variant = PiliButtonVariant.Selected,
            enabled = !state.busy,
            modifier = Modifier.weight(1f).testTag("online_alert_see"),
        )
    } else {
        val time = WebshopRules.acceptClock(order, state.now, state.minutes)
        WebshopButton(
            text = if (time == null) vueText("webshop_action_accept") else vueText("webshop_action_accept_at", "time" to time),
            onClick = callbacks.onAccept,
            variant = PiliButtonVariant.Primary,
            enabled = may,
            fontSize = AcceptSize,
            modifier = Modifier.weight(1f).testTag("online_alert_accept"),
        )
    }
}
