@file:Suppress("TooManyFunctions") // One function per part of the card.

package dev.nuagemagique.pilipos.feature.webshop

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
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
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.ui.format.formatCents
import dev.nuagemagique.pilipos.ui.text.LocalUiLanguage
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.AcceptFrom
import uniffi.pos_ffi.WebshopOrderSummary
import java.time.Instant

private val CardPadding = 18.dp
private val CardGap = 10.dp
private val TimesGap = 6.dp
private val EdgeBorder = 3.dp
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
    /** The minutes picked beside "Accepter"; null for the proposed ones. */
    val minutes: Long? = null,
)

/**
 * One online order (`<li class="card">` of `WebshopOrdersView.vue`), read from the top as the counter needs it: where
 * it comes from and its time, whose it is and the total, the service and the payment, the notices, the items and the
 * buttons. Test tags are prefixed `webshop_card_<id>`: `_channel`, `_time`, `_number`, `_customer`, `_total`,
 * `_service`, `_pay`, `_requested`, `_slip` and `_slip_print` (a kitchen ticket that did not come out), `_banner`,
 * `_changed`, `_review`, `_address`, `_phone`, `_item_<place>`, `_items_toggle`, `_extras`, `_change`, `_notes`,
 * `_cashier_only`, `_minutes_<minutes>`, `_reject`, `_resync`, `_collect_card`, `_delay`, `_reprint`, `_cancel`, `_primary`.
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
    val edge = edgeColor(order, context.now)
    Column(
        modifier =
            modifier
                .fillMaxWidth()
                .background(c.bgSecondary, shape)
                .border(if (edge != null) EdgeBorder else 1.dp, edge ?: c.border, shape)
                .padding(CardPadding)
                .testTag(tag),
        verticalArrangement = Arrangement.spacedBy(CardGap),
    ) {
        CardHead(order, context, tag)
        OrderIdentity(order, tag)
        CardChips(order, context.now, tag)
        CardNotices(order, context, callbacks, tag)
        Box(Modifier.fillMaxWidth().height(1.dp).background(c.border))
        CardItems(order, callbacks.onBoardMoved, tag)
        OrderExtras(order, tag)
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

/** The edge of a card: red for a new order nobody answers, green, amber or red against the promised time once accepted. */
@Composable
private fun edgeColor(
    order: WebshopOrderSummary,
    now: Instant,
): Color? = if (WebshopRules.isLate(order, now)) PiliTheme.colors.accentDanger else WebshopRules.pace(order, now)?.let { paceColor(it) }

@Composable
private fun paceColor(pace: Pace): Color =
    when (pace) {
        Pace.OnTime -> PiliTheme.colors.accentSuccess
        Pace.Soon -> PiliTheme.colors.accentWarning
        is Pace.Late -> PiliTheme.colors.accentDanger
    }

/**
 * What goes with the food and is no note: the extras (chopsticks, sauce) and the change to prepare. Test tags: [tag]
 * followed by `_extras` and `_change`.
 */
@Composable
internal fun OrderExtras(
    order: WebshopOrderSummary,
    tag: String,
) {
    val extras = WebshopRules.extras(order, LocalUiLanguage.current)
    if (extras.isNotEmpty()) {
        Text(
            text = vueText("webshop_extras", "list" to extras.joinToString(", ")),
            style = strongText(),
            color = PiliTheme.colors.textPrimary,
            modifier = Modifier.testTag("${tag}_extras"),
        )
    }
    val given = order.cashTenderedCents
    val change = order.cashChangeCents
    if (given != null && change != null) {
        Text(
            text = vueText("webshop_cash_change", "change" to formatCents(change), "given" to formatCents(given)),
            style = strongText(),
            color = PiliTheme.colors.accentWarning,
            modifier = Modifier.testTag("${tag}_change"),
        )
    }
}

/** Whom to call about the order: the customer, or the support of the platform with the code it asks for. */
@Composable
internal fun OrderPhoneText(
    phone: OrderPhone,
    modifier: Modifier = Modifier,
) {
    val support = phone.support
    val line =
        if (support == null) {
            vueText("webshop_phone_customer", "phone" to phone.number)
        } else {
            vueText("webshop_phone_support", "source" to support, "phone" to phone.number)
        }
    val code = phone.code?.let { vueText("webshop_phone_code", "code" to it) }
    Text(listOfNotNull(line, code).joinToString(" · "), style = strongText(), color = PiliTheme.colors.textPrimary, modifier = modifier)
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
        is KeyTime.ReadyAt -> PromisedTime(keyTime.time, keyTime.pace, modifier)
        is KeyTime.Ready -> PromisedTime(keyTime.time, keyTime.pace, modifier)
        KeyTime.InDelivery -> Text(vueText("webshop_status_in_delivery"), style = state, color = c.accentInfo, modifier = modifier)
        is KeyTime.Finished -> Text(vueText(keyTime.labelKey), style = state, color = c.textSecondary, modifier = modifier)
    }
}

/** The promised [time]; once it is past, how late the order is comes before it, in red. */
@Composable
private fun PromisedTime(
    time: String,
    pace: Pace?,
    modifier: Modifier,
) {
    val c = PiliTheme.colors
    val clock = PiliTheme.typography.price.copy(fontSize = TimeTextSize)
    val late = (pace as? Pace.Late)?.let { uiText(R.string.ui_webshop_late_by, "minutes" to it.minutes) }
    val text =
        buildAnnotatedString {
            late?.let { withStyle(SpanStyle(color = c.accentDanger, fontSize = StateTextSize)) { append("$it  ") } }
            append(time)
        }
    val color = if (pace == null || pace == Pace.OnTime) c.textPrimary else paceColor(pace)
    Text(text, style = clock, color = color, modifier = modifier)
}

/** The service, the payment and, on an order not answered yet, the time the customer asked for. */
@Composable
internal fun CardChips(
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
    callbacks: WebshopCallbacks,
    tag: String,
) {
    if (order.kitchenSlipMissing) MissingSlip(context, { callbacks.onPrintMissing(order) }, tag)
    WebshopRules.cancelledBannerKey(order, context.isManager)?.let { Banner(vueText(it), "${tag}_banner") }
    if (WebshopRules.changedAfterSigning(order)) Banner(vueText("webshop_changed_after_signing"), "${tag}_changed")
    if (WebshopRules.needsReview(order)) ReviewBlock(order, "${tag}_review")
    WebshopRules.deliveryAddress(order)?.let {
        Text(it, style = plainText(), color = PiliTheme.colors.textPrimary, modifier = Modifier.testTag("${tag}_address"))
    }
    WebshopRules.phone(order)?.let { OrderPhoneText(it, Modifier.testTag("${tag}_phone")) }
}

/** "Ticket cuisine non imprimé", with the button that prints it: the kitchen does not know the order yet. */
@Composable
private fun MissingSlip(
    context: CardContext,
    onPrint: () -> Unit,
    tag: String,
) {
    val c = PiliTheme.colors
    Row(
        modifier =
            Modifier
                .fillMaxWidth()
                .background(c.accentDanger, RoundedCornerShape(PiliTheme.dimens.radiusSm))
                .padding(horizontal = 12.dp, vertical = 8.dp)
                .testTag("${tag}_slip"),
        horizontalArrangement = Arrangement.spacedBy(CardGap),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(vueText("webshop_kitchen_missing"), style = strongText(), color = c.textOnAccent, modifier = Modifier.weight(1f))
        WebshopButton(
            text = vueText("webshop_action_reprint"),
            onClick = onPrint,
            enabled = !context.busy,
            modifier = Modifier.testTag("${tag}_slip_print"),
        )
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
 * The buttons: the side ones at their own width, then the main one over the rest of the row; an order that may be
 * cancelled has one side button more, so its main ones get a row of their own. Volt is kept for "Accepter", the one tap a
 * new order waits for; every other main action is filled in Brume.
 */
@Composable
private fun CardActions(
    order: WebshopOrderSummary,
    context: CardContext,
    callbacks: WebshopCallbacks,
    tag: String,
) {
    val main = WebshopRules.nextAction(order, context.isManager)
    val cancel = WebshopRules.cancelOffer(order) != null
    val sides = WebshopRules.canReject(order) || WebshopRules.canDelay(order) || WebshopRules.canReprint(order) || cancel
    if (main == null && !sides) return
    if (main == PrimaryAction.ACCEPT) {
        AcceptTimes(order, context.now, context.minutes, { callbacks.onPickMinutes(order, it) }, "${tag}_minutes")
    }
    if (cancel) {
        ActionRow { SideButtons(order, context, callbacks, tag, Modifier.weight(1f)) }
        main?.let { ActionRow { MainButtons(it, order, context, callbacks, tag) } }
        return
    }
    ActionRow {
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
private fun ActionRow(content: @Composable RowScope.() -> Unit) {
    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(CardGap),
        verticalAlignment = Alignment.CenterVertically,
        content = content,
    )
}

/** The most times on one row of a card (a third of the board) and of the alert. */
private const val CARD_TIMES_PER_ROW = 5
internal const val ALERT_TIMES_PER_ROW = 7

/**
 * "Prête à quelle heure ?" (`accept_choices`), the [picked] time or the proposed one filled: a tap only changes the time
 * "Accepter" shows and sends. More than [perRow] times take two rows. Nothing for a source that takes no other time.
 * Test tags: [tag] followed by the minutes.
 */
@Composable
internal fun AcceptTimes(
    order: WebshopOrderSummary,
    now: Instant,
    picked: Long?,
    onPick: (Long) -> Unit,
    tag: String,
    perRow: Int = CARD_TIMES_PER_ROW,
) {
    val offer = order.acceptChoices ?: return
    val choices = WebshopRules.acceptChoices(order, now)
    if (choices.isEmpty()) return
    val columns = if (choices.size <= perRow) choices.size else (choices.size + 1) / 2
    Column(verticalArrangement = Arrangement.spacedBy(TimesGap)) {
        Text(uiText(R.string.ui_online_times_title), style = strongText(), color = PiliTheme.colors.textPrimary)
        choices.chunked(columns).forEach { row ->
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(TimesGap)) {
                row.forEach { choice ->
                    val on = choice.minutes == (picked ?: offer.proposed)
                    TimeButton(
                        label = acceptLabel(offer.from, choice.minutes),
                        time = choice.clock,
                        onClick = { onPick(choice.minutes) },
                        variant = if (on) PiliButtonVariant.Selected else PiliButtonVariant.Secondary,
                        modifier = Modifier.weight(1f).semantics { selected = on }.testTag("${tag}_${choice.minutes}"),
                    )
                }
                // The times of a shorter second row keep the width of the first.
                repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
}

/** "30 min" from now, "Prévue" for the time the order has, "+10 min" after it. */
@Composable
private fun acceptLabel(
    from: AcceptFrom,
    minutes: Long,
): String =
    when {
        from == AcceptFrom.NOW -> uiText(R.string.ui_online_times_minutes, "minutes" to minutes)
        minutes == 0L -> uiText(R.string.ui_online_times_planned)
        else -> uiText(R.string.ui_webshop_delay_minutes, "minutes" to minutes)
    }

@Composable
private fun SideButtons(
    order: WebshopOrderSummary,
    context: CardContext,
    callbacks: WebshopCallbacks,
    tag: String,
    modifier: Modifier = Modifier,
) {
    // Refuser is the first button, outlined red and never filled, so it cannot be mistaken for Accepter (UX audit O1).
    if (WebshopRules.canReject(order)) {
        WebshopButton(
            text = vueText("webshop_action_reject"),
            onClick = { callbacks.onReject(order) },
            variant = PiliButtonVariant.DangerOutline,
            enabled = !context.busy && context.canTakePayment,
            modifier = modifier.testTag("${tag}_reject"),
        )
    }
    if (WebshopRules.canDelay(order)) {
        WebshopButton(vueText("webshop_delay_label"), { callbacks.onDelay(order) }, modifier.testTag("${tag}_delay"))
    }
    if (WebshopRules.canReprint(order)) {
        WebshopButton(vueText("webshop_action_reprint"), { callbacks.onReprint(order) }, modifier.testTag("${tag}_reprint"))
    }
    if (WebshopRules.cancelOffer(order) != null) {
        WebshopButton(
            text = uiText(R.string.ui_webshop_cancel),
            onClick = { callbacks.onCancel(order) },
            variant = PiliButtonVariant.DangerOutline,
            enabled = !context.busy,
            modifier = modifier.testTag("${tag}_cancel"),
        )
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
    val acceptTime = if (accept) WebshopRules.acceptClock(order, context.now, context.minutes) else null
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
