@file:Suppress("TooManyFunctions") // One function per part of the card.

package dev.nuagemagique.pilipos.feature.webshop

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.WebshopOrderSummary
import java.time.Instant

private val CardPadding = 18.dp
private val CardGap = 10.dp
private val LateBorder = 3.dp
private val ChipShape = RoundedCornerShape(8.dp)
private val ChipBorder = 2.dp
private val TimeTextSize = 32.sp
private val StateTextSize = 26.sp
private val AcceptTextSize = 26.sp

/** What a card needs besides its order. */
internal data class CardContext(
    val now: Instant,
    val isManager: Boolean,
    val busy: Boolean,
    /** False for an Apprenti (role waiter): accept, refuse, collect and complete are shown disabled (UX audit L6). */
    val canTakePayment: Boolean = true,
)

/**
 * One online order (`<li class="card">` of `WebshopOrdersView.vue`), read from the top as the counter needs it: where
 * it comes from and its time, whose it is and the total, the service and the payment, the notices, the items and the
 * buttons. Test tags are prefixed `webshop_card_<id>`: `_channel`, `_time`, `_number`, `_customer`, `_total`,
 * `_service`, `_pay`, `_requested`, `_banner`, `_changed`, `_review`, `_address`, `_item_<place>`, `_items_toggle`,
 * `_notes`, `_cashier_only`, `_reject`, `_resync`, `_collect_card`, `_delay`, `_reprint`, `_primary`.
 */
@Composable
internal fun WebshopCard(
    order: WebshopOrderSummary,
    context: CardContext,
    callbacks: WebshopCallbacks,
    modifier: Modifier = Modifier,
) {
    val c = PiliTheme.colors
    val shape = RoundedCornerShape(PiliTheme.dimens.radiusLg)
    val tag = "webshop_card_${order.id}"
    val late = WebshopRules.isLate(order, context.now)
    Column(
        modifier =
            modifier
                .fillMaxWidth()
                .background(c.bgSecondary, shape)
                .border(if (late) LateBorder else 1.dp, if (late) c.accentDanger else c.border, shape)
                .padding(CardPadding)
                .testTag(tag),
        verticalArrangement = Arrangement.spacedBy(CardGap),
    ) {
        CardHead(order, context, tag)
        OrderIdentity(order, tag)
        CardChips(order, context.now, tag)
        CardNotices(order, context, tag)
        Box(Modifier.fillMaxWidth().height(1.dp).background(c.border))
        CardItems(order, callbacks.onBoardMoved, tag)
        order.customerNotes?.takeIf { it.isNotBlank() }?.let {
            Text("“$it”", style = strongText(), color = c.accentWarning, modifier = Modifier.testTag("${tag}_notes"))
        }
        if (WebshopRules.cashierNoteNeeded(order, context.isManager, context.canTakePayment)) {
            Text(
                text = vueText("webshop_cashier_only"),
                style = strongText(),
                color = c.textSecondary,
                modifier = Modifier.testTag("${tag}_cashier_only"),
            )
        }
        CardActions(order, context, callbacks, tag)
    }
}

/** 20 sp: the smallest text of a card. */
@Composable
private fun plainText(): TextStyle = PiliTheme.typography.body.copy(fontSize = PiliTheme.typography.sizePrice)

@Composable
private fun strongText(): TextStyle = plainText().copy(fontWeight = PiliTheme.typography.weightBold)

@Composable
private fun CardHead(
    order: WebshopOrderSummary,
    context: CardContext,
    tag: String,
) {
    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceMd),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.weight(1f)) { ChannelMark(order.source, Modifier.testTag("${tag}_channel")) }
        WebshopRules.keyTime(order, context.now)?.let { KeyTimeText(it, Modifier.testTag("${tag}_time")) }
    }
}

@Composable
private fun KeyTimeText(
    keyTime: KeyTime,
    modifier: Modifier,
) {
    val c = PiliTheme.colors
    val t = PiliTheme.typography
    val clock = t.price.copy(fontSize = TimeTextSize)
    val state = t.body.copy(fontSize = StateTextSize, fontWeight = t.weightBold)
    when (keyTime) {
        is KeyTime.Waiting -> {
            val color = if (keyTime.late) c.accentDanger else c.accentWarning
            Text(vueText("webshop_time_waiting", "n" to keyTime.minutes), style = clock, color = color, modifier = modifier)
        }
        is KeyTime.ReadyAt -> Text(keyTime.time, style = clock, color = c.textPrimary, modifier = modifier)
        is KeyTime.Ready -> Text(keyTime.time, style = clock, color = c.textPrimary, modifier = modifier)
        KeyTime.InDelivery -> Text(vueText("webshop_status_in_delivery"), style = state, color = c.accentInfo, modifier = modifier)
        is KeyTime.Finished -> Text(vueText(keyTime.labelKey), style = state, color = c.textSecondary, modifier = modifier)
    }
}

/** The service, the payment and, on an order not answered yet, the time the customer asked for. */
@Composable
private fun CardChips(
    order: WebshopOrderSummary,
    now: Instant,
    tag: String,
) {
    val c = PiliTheme.colors
    val service = WebshopRules.serviceLabelKey(order)
    val payment = WebshopRules.paymentBadge(order)
    val requested = WebshopRules.requestedTime(order, now)
    if (service == null && payment == null && requested == null) return
    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(CardGap),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        service?.let { Chip(vueText(it), c.textPrimary, c.bgSurface, c.bgSurface, Modifier.testTag("${tag}_service")) }
        when (payment) {
            PaymentBadge.PAID ->
                Chip(vueText(payment.labelKey), c.accentSuccess, Color.Transparent, c.accentSuccess, Modifier.testTag("${tag}_pay"))
            PaymentBadge.DUE ->
                Chip(vueText(payment.labelKey), c.textOnAccent, c.accentWarning, c.accentWarning, Modifier.testTag("${tag}_pay"))
            null -> Unit
        }
        requested?.let {
            Text(
                text = vueText("webshop_time_requested", "time" to it),
                style = strongText(),
                color = c.textPrimary,
                textAlign = TextAlign.End,
                modifier = Modifier.weight(1f).testTag("${tag}_requested"),
            )
        }
    }
}

@Composable
private fun Chip(
    text: String,
    ink: Color,
    fill: Color,
    outline: Color,
    modifier: Modifier,
) {
    Text(
        text = text,
        style = strongText(),
        color = ink,
        maxLines = 1,
        modifier =
            modifier
                .background(fill, ChipShape)
                .border(ChipBorder, outline, ChipShape)
                .padding(horizontal = 12.dp, vertical = 4.dp),
    )
}

@Composable
private fun CardNotices(
    order: WebshopOrderSummary,
    context: CardContext,
    tag: String,
) {
    WebshopRules.cancelledBannerKey(order, context.isManager)?.let { Banner(vueText(it), "${tag}_banner") }
    if (WebshopRules.changedAfterSigning(order)) Banner(vueText("webshop_changed_after_signing"), "${tag}_changed")
    if (WebshopRules.needsReview(order)) ReviewBlock(order, "${tag}_review")
    WebshopRules.deliveryAddress(order)?.let {
        Text(it, style = plainText(), color = PiliTheme.colors.textPrimary, modifier = Modifier.testTag("${tag}_address"))
    }
}

/** An amber notice about the fiscal state of the order. */
@Composable
private fun Banner(
    text: String,
    tag: String,
) {
    Text(
        text = text,
        style = strongText(),
        color = PiliTheme.colors.textOnAccent,
        modifier =
            Modifier
                .fillMaxWidth()
                .background(PiliTheme.colors.accentWarning, RoundedCornerShape(PiliTheme.dimens.radiusSm))
                .padding(horizontal = 12.dp, vertical = 10.dp)
                .testTag(tag),
    )
}

/** An order that does not match the menu: never signed, the reasons are listed with what each one is about. */
@Composable
private fun ReviewBlock(
    order: WebshopOrderSummary,
    tag: String,
) {
    val c = PiliTheme.colors
    Column(
        modifier =
            Modifier
                .fillMaxWidth()
                .border(2.dp, c.accentDanger, RoundedCornerShape(PiliTheme.dimens.radiusSm))
                .padding(horizontal = 12.dp, vertical = 10.dp)
                .semantics(mergeDescendants = true) {}
                .testTag(tag),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Text(vueText("webshop_review_title"), style = strongText(), color = c.accentDanger)
        WebshopRules.reviewReasons(order).forEach { Text("• " + reasonText(it), style = plainText(), color = c.textPrimary) }
    }
}

/** The text of [reason], with what it is about: "Produit absent du menu : T-104". */
@Composable
private fun reasonText(reason: ReviewReason): String {
    val what = reason.subject ?: return vueText(reason.key)
    return when (reason.key) {
        // These two texts go on after the reason, so the name stands inside them.
        "webshop_attention_unknown_channel" -> vueText("webshop_attention_unknown_channel_named", "what" to what)
        "webshop_attention_sold_by_weight" -> vueText("webshop_attention_sold_by_weight_named", "what" to what)
        else -> vueText("webshop_attention_about", "reason" to vueText(reason.key).trimEnd('.', '。'), "what" to what)
    }
}

/**
 * The buttons: the side ones at their own width, then the main one over the rest of the row. Volt is kept for
 * "Accepter", the one tap a new order waits for; every other main action is filled in Brume.
 */
@Composable
private fun CardActions(
    order: WebshopOrderSummary,
    context: CardContext,
    callbacks: WebshopCallbacks,
    tag: String,
) {
    val main = WebshopRules.nextAction(order, context.isManager)
    val sides = WebshopRules.canReject(order) || WebshopRules.canDelay(order) || WebshopRules.canReprint(order)
    if (main == null && !sides) return
    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(CardGap),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        SideButtons(order, context, callbacks, tag)
        if (WebshopRules.needsReview(order)) {
            WebshopButton(
                text = vueText("webshop_action_resync"),
                onClick = { callbacks.onResync(order) },
                variant = PiliButtonVariant.Selected,
                enabled = !context.busy,
                modifier = Modifier.weight(1f).testTag("${tag}_resync"),
            )
        }
        main?.let { MainButtons(it, order, context, callbacks, tag) }
    }
}

@Composable
private fun SideButtons(
    order: WebshopOrderSummary,
    context: CardContext,
    callbacks: WebshopCallbacks,
    tag: String,
) {
    // Refuser is the first button, outlined red and never filled, so it cannot be mistaken for Accepter (UX audit O1).
    if (WebshopRules.canReject(order)) {
        WebshopButton(
            text = vueText("webshop_action_reject"),
            onClick = { callbacks.onReject(order) },
            variant = PiliButtonVariant.DangerOutline,
            enabled = !context.busy && context.canTakePayment,
            modifier = Modifier.testTag("${tag}_reject"),
        )
    }
    if (WebshopRules.canDelay(order)) {
        WebshopButton(vueText("webshop_delay_label"), { callbacks.onDelay(order) }, Modifier.testTag("${tag}_delay"))
    }
    if (WebshopRules.canReprint(order)) {
        WebshopButton(vueText("webshop_action_reprint"), { callbacks.onReprint(order) }, Modifier.testTag("${tag}_reprint"))
    }
}

@Composable
private fun RowScope.MainButtons(
    action: PrimaryAction,
    order: WebshopOrderSummary,
    context: CardContext,
    callbacks: WebshopCallbacks,
    tag: String,
) {
    val enabled = !context.busy && (context.canTakePayment || !action.needsCashier)
    val collectCard = WebshopRules.canCollectByCard(order)
    val collecting = action == PrimaryAction.COLLECT_CASH
    if (collectCard) {
        // Card or cash are equal choices; beside another main action the card is a side button.
        WebshopButton(
            text = vueText("method_card"),
            onClick = { callbacks.onCollectCard(order) },
            variant = if (collecting) PiliButtonVariant.Selected else PiliButtonVariant.Secondary,
            enabled = !context.busy && context.canTakePayment,
            modifier = (if (collecting) Modifier.weight(1f) else Modifier).testTag("${tag}_collect_card"),
        )
    }
    val accept = action == PrimaryAction.ACCEPT
    val acceptTime = if (accept) WebshopRules.acceptClock(order, context.now) else null
    WebshopButton(
        text =
            when {
                acceptTime != null -> vueText("webshop_action_accept_at", "time" to acceptTime)
                collecting && collectCard -> vueText("method_cash")
                else -> vueText(action.labelKey)
            },
        onClick = { callbacks.onPrimary(order) },
        variant = if (accept) PiliButtonVariant.Primary else PiliButtonVariant.Selected,
        enabled = enabled,
        fontSize = if (accept) AcceptTextSize else PiliTheme.typography.sizeLg,
        modifier = Modifier.weight(1f).testTag("${tag}_primary"),
    )
}
