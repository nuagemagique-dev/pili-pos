@file:Suppress("TooManyFunctions")

package dev.nuagemagique.pilipos.feature.checkout

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.ui.components.NumPad
import dev.nuagemagique.pilipos.ui.components.PiliButton
import dev.nuagemagique.pilipos.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.ui.components.TicketMediumPicker
import dev.nuagemagique.pilipos.ui.components.TicketMediumPickerState
import dev.nuagemagique.pilipos.ui.components.defaultTicketMediumPickerTexts
import dev.nuagemagique.pilipos.ui.format.BilingualName
import dev.nuagemagique.pilipos.ui.format.CashDisplay
import dev.nuagemagique.pilipos.ui.format.LineAmount
import dev.nuagemagique.pilipos.ui.format.bilingualName
import dev.nuagemagique.pilipos.ui.format.formatCents
import dev.nuagemagique.pilipos.ui.format.formatEuro
import dev.nuagemagique.pilipos.ui.text.LocalUiLanguage
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONTokener
import uniffi.pos_ffi.CartLine
import uniffi.pos_ffi.EftPayment
import uniffi.pos_ffi.OrderType
import uniffi.pos_ffi.PaymentMethod
import uniffi.pos_ffi.RequestedMedium
import uniffi.pos_ffi.TicketDeliveryRequest

private val MethodHeight = 80.dp
private val SplitButtonWidth = 72.dp
private val DishRowHeight = 72.dp
private val DishTouch = 48.dp
private val DishBorder = 2.dp
private val DishCountWidth = 72.dp

/** Same width for every amount of the list, so the minus and plus of all the dishes line up. */
private val DishAmountWidth = 84.dp
private const val DONE_ALPHA = 0.4f
private const val STEP_DISABLED_ALPHA = 0.35f
private val SplitOtherWidth = 128.dp
private val SplitDishesWidth = 176.dp
private val SplitHeight = 64.dp
private val CoversHintStroke = 2.dp
private val ChipMinHeight = 72.dp
private val ExactHeight = 80.dp
private val QuickHeight = 64.dp
private val EntryDisplayHeight = 80.dp
private val PadWidth = 296.dp
private val ValidateHeight = 88.dp
private val ActionHeight = 88.dp
private val SecondaryHeight = 64.dp
private val Hairline = 1.dp
private val CurrentBorder = 2.dp

/** The label of a till method (`method_cash`, `method_card`, `method_meal_voucher`). */
@Composable
private fun methodLabel(method: PaymentMethod): String =
    when (method) {
        PaymentMethod.CASH -> vueText("method_cash")
        PaymentMethod.CARD -> vueText("method_card")
        PaymentMethod.MEAL_VOUCHER -> vueText("method_meal_voucher")
        PaymentMethod.GIFT_VOUCHER -> vueText("method_gift_voucher")
        else -> method.name
    }

private fun methodTag(method: PaymentMethod): String =
    when (method) {
        PaymentMethod.CASH -> "checkout_method_cash"
        PaymentMethod.CARD -> "checkout_method_card"
        PaymentMethod.GIFT_VOUCHER -> "checkout_method_gift_voucher"
        else -> "checkout_method_meal_voucher"
    }

/** The payment panel: the methods, the equal split, the part row, the amount entry and the ticket medium. */
@Composable
internal fun PayPanel(
    state: CheckoutUiState,
    callbacks: CheckoutCallbacks,
    picker: TicketMediumPickerState,
    modifier: Modifier = Modifier,
) {
    val d = PiliTheme.dimens
    Column(
        modifier = modifier.padding(d.spaceLg).testTag("checkout_pay_panel"),
        verticalArrangement = Arrangement.spacedBy(d.spaceMd),
    ) {
        MethodRow(state, callbacks)
        SplitRow(state, callbacks)
        if (state.amounts.chips.size > 1) ChipRow(state)
        EntryArea(state, callbacks, Modifier.weight(1f).fillMaxWidth())
        if (state.mailStatus?.configured == true && state.taken.isEmpty()) TicketRow(state, callbacks, picker)
    }
}

@Composable
private fun MethodRow(
    state: CheckoutUiState,
    callbacks: CheckoutCallbacks,
) {
    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceMd),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        // After a part left a rest, one row names it ("Reste 12,30 € :") before the methods that can still pay it.
        if (state.showRest) {
            Text(
                text = vueText("rest_methods", "amount" to formatCents(state.amounts.restShownCents)),
                style = PiliTheme.typography.title,
                color = PiliTheme.colors.accentWarning,
                modifier = Modifier.testTag("checkout_rest_label"),
            )
        }
        state.methods.forEach { method ->
            PiliButton(
                text = methodLabel(method),
                onClick = { callbacks.onMethod(method) },
                variant = if (state.method == method) PiliButtonVariant.Selected else PiliButtonVariant.Secondary,
                modifier = Modifier.weight(1f).height(MethodHeight).testTag(methodTag(method)),
            )
        }
    }
}

/**
 * Split in 1 to 4 equal parts, "Autre" (2 to 20 on a pad) or "Par plats" (the dishes checked for each part), only
 * before the first part is taken (UX guide section 7.4, UX audit P3).
 */
@Composable
private fun SplitRow(
    state: CheckoutUiState,
    callbacks: CheckoutCallbacks,
) {
    val d = PiliTheme.dimens
    Row(horizontalArrangement = Arrangement.spacedBy(d.spaceSm), verticalAlignment = Alignment.CenterVertically) {
        Text(vueText("split_into"), style = PiliTheme.typography.label, color = PiliTheme.colors.textSecondary)
        for (n in 1..SPLIT_QUICK_MAX) {
            PiliButton(
                text = n.toString(),
                onClick = { callbacks.onSplit(n) },
                variant = if (!state.dishMode && state.splitCount == n) PiliButtonVariant.Selected else PiliButtonVariant.Secondary,
                enabled = (!state.dishMode && state.splitCount == n) || state.splitAllowed(n),
                modifier =
                    Modifier.width(
                        SplitButtonWidth,
                    ).height(SplitHeight).then(coversHint(state.coversSplit == n && !state.otherActive)).testTag("checkout_split_$n"),
            )
        }
        PiliButton(
            text = if (state.otherActive) vueText("split_other_n", "n" to state.splitCount) else vueText("split_other"),
            onClick = callbacks.onSplitOther,
            variant = if (state.otherActive) PiliButtonVariant.Selected else PiliButtonVariant.Secondary,
            enabled = state.otherAllowed,
            modifier =
                Modifier
                    .width(SplitOtherWidth)
                    .height(SplitHeight)
                    .then(coversHint((state.coversSplit ?: 0) > SPLIT_QUICK_MAX && !state.otherActive))
                    .testTag("checkout_split_other"),
        )
        Text(vueText("equal_parts"), style = PiliTheme.typography.body, color = PiliTheme.colors.textSecondary)
        // The covers of the table (UX audit T5): a hint for the number of equal parts, "4 couverts".
        state.coversSplit?.let {
            Text(
                vueText("covers_n", "n" to it),
                style = PiliTheme.typography.body.copy(fontWeight = PiliTheme.typography.weightBold),
                color = PiliTheme.colors.textSecondary,
                modifier = Modifier.testTag("checkout_split_covers"),
            )
        }
        PiliButton(
            text = vueText("split_dishes"),
            onClick = callbacks.onSplitDishes,
            variant = if (state.dishMode) PiliButtonVariant.Selected else PiliButtonVariant.Secondary,
            enabled = state.dishesAllowed,
            modifier = Modifier.width(SplitDishesWidth).height(SplitHeight).testTag("checkout_split_dishes"),
        )
    }
}

/** A thin outline on the split button that matches the covers of the table (UX audit T5); nothing for the others. */
@Composable
private fun coversHint(marked: Boolean): Modifier =
    if (marked) {
        Modifier.border(
            CoversHintStroke,
            PiliTheme.colors.textSecondary,
            RoundedCornerShape(PiliTheme.dimens.radiusMd),
        )
    } else {
        Modifier
    }

/** Every part: taken, the current one, and the ones to come. */
@Composable
private fun ChipRow(state: CheckoutUiState) {
    val c = PiliTheme.colors
    val d = PiliTheme.dimens
    val t = PiliTheme.typography
    Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(d.spaceSm)) {
        state.amounts.chips.forEachIndexed { index, chip ->
            val fill =
                when (chip.state) {
                    ChipState.PAID -> c.selectedBg
                    ChipState.CURRENT -> c.bgSurface
                    ChipState.NEXT -> c.bgSecondary
                }
            val shape = RoundedCornerShape(d.radiusMd)
            val current = chip.state == ChipState.CURRENT
            val borderWidth = if (current) CurrentBorder else Hairline
            val borderColor = if (current) c.accentPrimary else c.border
            Column(
                modifier =
                    Modifier
                        .weight(1f)
                        .fillMaxHeight()
                        .heightIn(min = ChipMinHeight)
                        .background(fill, shape)
                        .border(borderWidth, borderColor, shape)
                        .padding(horizontal = d.spaceSm, vertical = d.spaceXs)
                        .semantics(mergeDescendants = true) {}
                        .testTag("checkout_chip_$index"),
                verticalArrangement = Arrangement.Center,
            ) {
                Text(
                    vueText("part_n", "n" to (index + 1)),
                    style = t.label,
                    color = if (chip.state == ChipState.PAID) c.selectedFg else c.textSecondary,
                )
                Text(
                    text = chipLabel(chip),
                    style = t.figure.copy(fontSize = t.sizeSm, fontWeight = t.weightBold),
                    color = if (chip.state == ChipState.PAID) c.selectedFg else c.textPrimary,
                )
            }
        }
    }
}

@Composable
private fun chipLabel(chip: PartChip): String {
    val amount = formatCents(chip.amountCents)
    val method = chip.method?.let { methodLabel(it) } ?: ""
    return when (chip.state) {
        ChipState.PAID -> uiText(R.string.ui_checkout_chip_paid, "method" to method, "amount" to amount)
        ChipState.CURRENT -> uiText(R.string.ui_checkout_chip_current, "method" to method, "amount" to amount)
        ChipState.NEXT -> uiText(R.string.ui_checkout_chip_next, "amount" to amount)
    }
}

/** The shortcuts and the hints on the left, the entry display and the pad on the right. */
@Composable
private fun EntryArea(
    state: CheckoutUiState,
    callbacks: CheckoutCallbacks,
    modifier: Modifier,
) {
    val d = PiliTheme.dimens
    val cash = state.method == PaymentMethod.CASH
    Row(modifier, horizontalArrangement = Arrangement.spacedBy(d.spaceLg)) {
        Column(Modifier.weight(1f).fillMaxHeight(), verticalArrangement = Arrangement.spacedBy(d.spaceMd)) {
            Text(
                text = if (cash) vueText("amount_received") else vueText("amount"),
                style = PiliTheme.typography.label,
                color = PiliTheme.colors.textSecondary,
            )
            ExactButton(state, callbacks.onExact)
            if (cash) {
                QuickAmounts(state, callbacks.onQuick)
                ChangeBox(state)
            } else {
                CardHints(state, callbacks)
            }
        }
        Column(Modifier.width(PadWidth), verticalArrangement = Arrangement.spacedBy(d.spaceMd)) {
            EntryDisplay(state, cash)
            NumPad(
                onKey = callbacks.onKey,
                clearLabel = uiText(R.string.ui_common_numpad_clear),
                backspaceLabel = uiText(R.string.ui_common_numpad_backspace),
            )
        }
    }
}

/** The exact amount: the rounded cash due for cash (with the exact amount under it), the part for card. */
@Composable
private fun ExactButton(
    state: CheckoutUiState,
    onExact: () -> Unit,
) {
    val cash = state.method == PaymentMethod.CASH
    val shown = if (cash) state.amounts.roundedDueCents else state.amounts.dueCents
    PiliButton(
        onClick = onExact,
        variant = if (state.exactActive) PiliButtonVariant.Selected else PiliButtonVariant.Secondary,
        modifier = Modifier.fillMaxWidth().height(ExactHeight).testTag("checkout_exact"),
    ) {
        Text(vueText("exact"), style = PiliTheme.typography.body.copy(fontWeight = PiliTheme.typography.weightBold))
        Column(Modifier.weight(1f), horizontalAlignment = Alignment.End) {
            Text(
                text = formatEuro(shown),
                style = PiliTheme.typography.price,
                modifier = Modifier.testTag("checkout_exact_amount"),
            )
            if (cash && state.amounts.roundedDueCents != state.amounts.dueCents) {
                Text(
                    text = vueText("exact_rounded", "exact" to formatCents(state.amounts.dueCents)),
                    style = PiliTheme.typography.label,
                    modifier = Modifier.testTag("checkout_exact_rounded"),
                )
            }
        }
    }
}

@Composable
private fun QuickAmounts(
    state: CheckoutUiState,
    onQuick: (Long) -> Unit,
) {
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm)) {
        state.amounts.quickAmountsCents.forEach { quick ->
            PiliButton(
                text = formatEuro(quick),
                onClick = { onQuick(quick) },
                variant = if (state.quickActive(quick)) PiliButtonVariant.Selected else PiliButtonVariant.Secondary,
                modifier = Modifier.weight(1f).height(QuickHeight).testTag("checkout_quick_$quick"),
            )
        }
    }
}

/** The change to give back, or a dash while the cash handed over does not cover the rounded due. */
@Composable
private fun ChangeBox(state: CheckoutUiState) {
    val c = PiliTheme.colors
    val d = PiliTheme.dimens
    val t = PiliTheme.typography
    val covered = state.canPayCash
    Row(
        modifier =
            Modifier
                .fillMaxWidth()
                .background(c.bgSecondary, RoundedCornerShape(d.radiusMd))
                .padding(d.spaceMd)
                .testTag("checkout_change"),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(vueText("change"), style = t.label, color = c.textSecondary)
        Text(
            text = if (covered) formatEuro(state.changeCents) else "-",
            style = t.price.copy(fontSize = t.sizeXl),
            color = if (covered) c.accentSuccess else c.textSecondary,
            modifier = Modifier.testTag("checkout_change_value"),
        )
    }
}

@Composable
private fun CardHints(
    state: CheckoutUiState,
    callbacks: CheckoutCallbacks,
) {
    val c = PiliTheme.colors
    val t = PiliTheme.typography
    if (state.exactTooHigh) {
        Text(
            text = vueText("amount_over_rest"),
            style = t.body.copy(fontWeight = t.weightBold),
            color = c.accentDanger,
            modifier = Modifier.testTag("checkout_too_high"),
        )
    }
    if (state.method == PaymentMethod.CARD && state.eftActive) CardModeRow(state, callbacks)
    Text(
        text = if (state.viaTerminal) uiText(R.string.ui_eft_hint_terminal) else uiText(R.string.ui_checkout_card_on_terminal),
        style = t.body,
        color = c.textSecondary,
        modifier = Modifier.testTag("checkout_card_hint"),
    )
}

/** "Terminal" or "Saisie manuelle": the card part is charged on the linked terminal, or typed by hand (terminal down). */
@Composable
private fun CardModeRow(
    state: CheckoutUiState,
    callbacks: CheckoutCallbacks,
) {
    Row(Modifier.fillMaxWidth().testTag("checkout_eft_mode"), horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm)) {
        PiliButton(
            text = uiText(R.string.ui_eft_mode_terminal),
            onClick = { callbacks.onCardManual(false) },
            variant = if (!state.cardManual) PiliButtonVariant.Selected else PiliButtonVariant.Secondary,
            modifier = Modifier.weight(1f).height(QuickHeight).testTag("checkout_eft_mode_terminal"),
        )
        PiliButton(
            text = uiText(R.string.ui_eft_mode_manual),
            onClick = { callbacks.onCardManual(true) },
            variant = if (state.cardManual) PiliButtonVariant.Selected else PiliButtonVariant.Secondary,
            modifier = Modifier.weight(1f).height(QuickHeight).testTag("checkout_eft_mode_manual"),
        )
    }
}

/** What is typed, read as cents like a payment terminal and shown with two decimals. */
@Composable
private fun EntryDisplay(
    state: CheckoutUiState,
    cash: Boolean,
) {
    val c = PiliTheme.colors
    val d = PiliTheme.dimens
    val t = PiliTheme.typography
    Row(
        modifier =
            Modifier
                .fillMaxWidth()
                .height(EntryDisplayHeight)
                .background(c.bgSecondary, RoundedCornerShape(d.radiusMd))
                .padding(horizontal = d.spaceMd),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(if (cash) vueText("received") else vueText("amount"), style = t.label, color = c.textSecondary)
        Text(
            text = formatCents(state.entryCents),
            style = t.price.copy(fontSize = t.sizeXl),
            color = if (cash) c.textPrimary else c.accentPrimary,
            maxLines = 1,
            modifier = Modifier.testTag("checkout_entry"),
        )
    }
}

/** The ticket medium (note 05): shown only when e-mail is configured and before the first part is taken. */
@Composable
private fun TicketRow(
    state: CheckoutUiState,
    callbacks: CheckoutCallbacks,
    picker: TicketMediumPickerState,
) {
    Row(
        modifier = Modifier.fillMaxWidth().testTag("checkout_ticket_row"),
        horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceMd),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(vueText("ticket_medium"), style = PiliTheme.typography.label, color = PiliTheme.colors.textSecondary)
        Box(Modifier.weight(1f)) {
            TicketMediumPicker(
                mailStatus = state.mailStatus,
                request = state.deliveryRequest ?: TicketDeliveryRequest(RequestedMedium.PAPER, null),
                state = picker,
                onPaper = callbacks.onPaper,
                texts = defaultTicketMediumPickerTexts(),
            )
        }
    }
}

// ── The recap ─────────────────────────────────────────────────────

/** The recap of the order, the total, the parts taken, what is left and the actions. */
@Composable
internal fun SummaryPanel(
    state: CheckoutUiState,
    callbacks: CheckoutCallbacks,
    modifier: Modifier = Modifier,
) {
    val c = PiliTheme.colors
    Column(modifier.background(c.bgSecondary).testTag("checkout_summary")) {
        SummaryHead(state)
        state.bill?.let { BillBanner(it) }
        Column(
            modifier =
                Modifier
                    .weight(1f)
                    .fillMaxWidth()
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = PiliTheme.dimens.spaceMd),
            verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm),
        ) {
            if (state.dishMode) {
                DishHint(state)
                state.dishRows.forEachIndexed { index, row ->
                    DishLine(row, state.summary.amounts.getOrNull(index), state, callbacks)
                }
            } else {
                state.summary.lines.forEachIndexed { index, line ->
                    SummaryLine(line, state.summary.amounts.getOrNull(index), state)
                }
            }
        }
        SummaryFoot(state, callbacks)
    }
}

/** This order is one person's bill: it gets its own ticket, and the rest stays on the table. */
@Composable
private fun BillBanner(bill: SeparateBill) {
    val c = PiliTheme.colors
    val d = PiliTheme.dimens
    val t = PiliTheme.typography
    Column(Modifier.fillMaxWidth().background(c.bgPrimary).padding(d.spaceMd).testTag("checkout_bill_banner")) {
        Text(uiText(R.string.ui_checkout_bill_title), style = t.body.copy(fontWeight = t.weightBold), color = c.textPrimary)
        Text(
            text = uiText(R.string.ui_checkout_bill_rest, "amount" to formatCents(bill.remainingCents)),
            style = t.body,
            color = c.textSecondary,
            modifier = Modifier.testTag("checkout_bill_rest"),
        )
    }
}

/** "Cochez les plats de cette part", or how many units the part has. */
@Composable
private fun DishHint(state: CheckoutUiState) {
    Text(
        text = if (state.pickedTotal > 0) vueText("dish_picked", "n" to state.pickedTotal) else vueText("dish_pick_hint"),
        style = PiliTheme.typography.body.copy(fontWeight = PiliTheme.typography.weightBold),
        color = PiliTheme.colors.textSecondary,
        modifier = Modifier.testTag("checkout_dish_hint"),
    )
}

/**
 * A dish of the split by dishes: a checkbox, the dish, for several units a minus, "picked / left" and a plus beside
 * it (never under the name, which wraps in its own column), and its net. A line with no unit left is greyed and cannot
 * be checked (`dish-line` of the Vue view).
 */
@Composable
private fun DishLine(
    row: DishRow,
    amount: LineAmount?,
    state: CheckoutUiState,
    callbacks: CheckoutCallbacks,
) {
    val c = PiliTheme.colors
    val d = PiliTheme.dimens
    val t = PiliTheme.typography
    val line = row.line
    val name = bilingualName(line, LocalUiLanguage.current, state.labelMode)
    val done = row.left == 0
    val on = row.picked > 0
    val fill = if (on) c.selectedBg else Color.Transparent
    val ink = if (on) c.selectedFg else c.textPrimary
    // A finished row dims its checkbox, name and amount only: the "payé" label keeps its contrast (UX guide §5.3).
    val doneAlpha = if (done) DONE_ALPHA else 1f
    Row(
        modifier =
            Modifier
                .fillMaxWidth()
                .background(fill, RoundedCornerShape(d.radiusSm))
                .toggleable(
                    value = on && row.picked >= row.left,
                    enabled = !done,
                    role = Role.Checkbox,
                    onValueChange = { callbacks.onDishToggle(line.id) },
                ).heightIn(min = DishRowHeight)
                .padding(d.spaceSm)
                .testTag("checkout_dish_${line.id}"),
        horizontalArrangement = Arrangement.spacedBy(d.spaceMd),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            Modifier
                .alpha(doneAlpha)
                .size(DishTouch)
                .border(DishBorder, if (on) c.selectedFg else c.border, RoundedCornerShape(d.radiusSm))
                .testTag("checkout_dish_check_${line.id}"),
            contentAlignment = Alignment.Center,
        ) {
            if (on) Text(if (row.picked >= row.left) "✓" else "–", style = t.title, color = ink)
        }
        DishLabel(row, name, on, ink, Modifier.weight(1f))
        if (line.quantity > 1 && !done) DishStepper(row, ink, callbacks)
        Text(
            text = (amount as? LineAmount.Total)?.let { formatCents(it.cents) } ?: "",
            style = t.figure.copy(fontWeight = t.weightBold),
            color = ink,
            textAlign = TextAlign.End,
            modifier = Modifier.widthIn(min = DishAmountWidth).alpha(doneAlpha),
        )
    }
}

/** The name of a dish and its paid mention. */
@Composable
private fun DishLabel(
    row: DishRow,
    name: BilingualName,
    on: Boolean,
    ink: Color,
    modifier: Modifier,
) {
    val c = PiliTheme.colors
    val t = PiliTheme.typography
    val line = row.line
    val done = row.left == 0
    val doneAlpha = if (done) DONE_ALPHA else 1f
    Column(modifier) {
        Text(
            text = "${uiText(R.string.ui_checkout_line_qty, "quantity" to line.quantity)} ${name.primary}",
            style = t.body.copy(fontWeight = t.weightBold),
            color = ink,
            modifier = Modifier.alpha(doneAlpha).testTag("checkout_dish_name_${line.id}"),
        )
        name.secondary?.let { Text(it, style = t.label, color = if (on) ink else c.textSecondary, modifier = Modifier.alpha(doneAlpha)) }
        if (row.paid > 0) {
            val paid = if (done) vueText("dish_paid") else vueText("dish_paid_of", "paid" to row.paid, "n" to line.quantity)
            Text(
                text = paid,
                style = t.label.copy(fontWeight = t.weightBold),
                color = if (on) ink else c.accentSuccess,
                modifier = Modifier.testTag("checkout_dish_paid_${line.id}"),
            )
        }
    }
}

/** The minus, "picked / left" and plus of a dish of several units: one unit more or less for the part. */
@Composable
private fun DishStepper(
    row: DishRow,
    ink: Color,
    callbacks: CheckoutCallbacks,
) {
    val d = PiliTheme.dimens
    val t = PiliTheme.typography
    val id = row.line.id
    Row(horizontalArrangement = Arrangement.spacedBy(d.spaceSm), verticalAlignment = Alignment.CenterVertically) {
        DishStep("−", vueText("dish_less"), row.picked > 0, "checkout_dish_minus_$id") { callbacks.onDishStep(id, -1) }
        Text(
            text = "${row.picked} / ${row.left}",
            style = t.figure.copy(fontWeight = t.weightBold),
            color = ink,
            modifier = Modifier.width(DishCountWidth).testTag("checkout_dish_count_$id"),
            textAlign = TextAlign.Center,
        )
        DishStep("+", vueText("dish_more"), row.picked < row.left, "checkout_dish_plus_$id") { callbacks.onDishStep(id, 1) }
    }
}

@Composable
private fun DishStep(
    glyph: String,
    description: String,
    enabled: Boolean,
    tag: String,
    onClick: () -> Unit,
) {
    val c = PiliTheme.colors
    Box(
        Modifier
            .size(DishTouch)
            .alpha(if (enabled) 1f else STEP_DISABLED_ALPHA)
            .background(c.bgSurface, RoundedCornerShape(PiliTheme.dimens.radiusSm))
            .clickable(enabled = enabled, role = Role.Button, onClickLabel = description, onClick = onClick)
            .testTag(tag),
        contentAlignment = Alignment.Center,
    ) {
        Text(glyph, style = PiliTheme.typography.title, color = c.textPrimary)
    }
}

@Composable
private fun SummaryHead(state: CheckoutUiState) {
    val d = PiliTheme.dimens
    val t = PiliTheme.typography
    val where =
        when {
            state.online -> vueText("online_orders")
            state.orderType == OrderType.DINE_IN && state.tableNumber != null ->
                uiText(R.string.ui_checkout_table, "table" to vueText("table"), "number" to (state.tableLabel ?: state.tableNumber))
            else -> vueText("takeaway_badge")
        }
    Row(
        modifier = Modifier.fillMaxWidth().padding(d.spaceMd),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = uiText(R.string.ui_checkout_title, "order" to vueText("order"), "where" to where),
            style = t.title,
            color = PiliTheme.colors.textPrimary,
            modifier = Modifier.testTag("checkout_title"),
        )
        Text(
            text = vueText("items_count", "n" to state.itemCount),
            style = t.body,
            color = PiliTheme.colors.textSecondary,
            modifier = Modifier.testTag("checkout_item_count"),
        )
    }
}

@Composable
private fun SummaryLine(
    line: CartLine,
    amount: LineAmount?,
    state: CheckoutUiState,
) {
    val c = PiliTheme.colors
    val d = PiliTheme.dimens
    val t = PiliTheme.typography
    val name = bilingualName(line, LocalUiLanguage.current, state.labelMode)
    val notes = lineNotes(line.modifiersJson)
    Column(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}.testTag("checkout_line_${line.id}")) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(d.spaceSm),
            verticalAlignment = Alignment.Top,
        ) {
            Text(uiText(R.string.ui_checkout_line_qty, "quantity" to line.quantity), style = t.figure, color = c.textSecondary)
            Column(Modifier.weight(1f)) {
                Text(name.primary, style = t.body.copy(fontWeight = t.weightBold), color = c.textPrimary)
                name.secondary?.let { Text(it, style = t.label, color = c.textSecondary) }
                notes?.let { Text(it, style = t.label, color = c.accentWarning) }
            }
            Text(
                text =
                    when (amount) {
                        is LineAmount.Total -> formatCents(amount.cents)
                        is LineAmount.PerUnit ->
                            uiText(R.string.ui_checkout_per_unit, "quantity" to amount.quantity, "unit" to formatCents(amount.unitCents))
                        null -> ""
                    },
                style = t.figure.copy(fontWeight = t.weightBold),
                color = c.textPrimary,
                textAlign = TextAlign.End,
            )
        }
        // The public price changes of the line (a till discount), under it.
        line.priceChanges.forEachIndexed { index, change ->
            Row(
                Modifier.fillMaxWidth().testTag("checkout_line_${line.id}_change_$index"),
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(change.name, style = t.label, color = c.accentWarning)
                Text(formatCents(change.amountCents), style = t.figure.copy(fontSize = t.sizeSm), color = c.accentWarning)
            }
        }
    }
}

/** The notes or modifiers of a line, when it has some: a JSON list of strings, or a plain string (Vue `lineNotes`). */
internal fun lineNotes(raw: String?): String? {
    if (raw.isNullOrEmpty()) return null
    return try {
        when (raw.first()) {
            '[' -> JSONArray(raw).let { list -> (0 until list.length()).joinToString(" · ") { list.opt(it).toString() } }.ifEmpty { null }
            '"' -> (JSONTokener(raw).nextValue() as? String)?.ifEmpty { null }
            // Anything else is shown as is, as Vue does for text that is not a list or a string.
            else -> raw
        }
    } catch (_: JSONException) {
        // Not JSON: shown as is.
        raw
    }
}

@Suppress("LongMethod") // Total, rest to collect with its rounding, and change: one row each.
@Composable
private fun SummaryFoot(
    state: CheckoutUiState,
    callbacks: CheckoutCallbacks,
) {
    val c = PiliTheme.colors
    val d = PiliTheme.dimens
    val t = PiliTheme.typography
    Column(
        modifier = Modifier.fillMaxWidth().background(c.bgPrimary).padding(d.spaceMd),
        verticalArrangement = Arrangement.spacedBy(d.spaceSm),
    ) {
        if (state.summary.discountCents != 0L) {
            val before = CashDisplay.subtotalBeforeDiscountCents(state.totalCents, state.summary.discountCents)
            FootRow(
                vueText("checkout_subtotal"),
                uiText(R.string.ui_checkout_amount_eur, "amount" to formatCents(before)),
                "checkout_subtotal",
            )
            FootRow(
                vueText("checkout_discount"),
                uiText(R.string.ui_checkout_amount_eur, "amount" to formatCents(state.summary.discountCents)),
                "checkout_discount",
            )
        }
        FootRow(vueText("total"), uiText(R.string.ui_checkout_amount_eur, "amount" to formatCents(state.totalCents)), "checkout_total")
        state.taken.forEachIndexed { index, part -> TakenRow(index, part) }
        state.eftOpen.forEach { OpenPaymentRow(it, callbacks.onVerify) }
        // One figure for the cashier: what to collect, rounded for cash, with the rounding under it in small
        // (UX review 2026-12-18 section 2.1). The exact total stays the row above.
        val rounding = state.amounts.restShownCents - state.amounts.restCents
        FootRow(
            if (state.method == PaymentMethod.CASH && state.taken.isEmpty()) {
                uiText(
                    R.string.ui_checkout_to_collect,
                )
            } else {
                vueText("rest_to_pay")
            },
            uiText(R.string.ui_checkout_amount_eur, "amount" to formatCents(state.amounts.restShownCents)),
            "checkout_rest",
            emphasised = true,
        )
        if (rounding != 0L) {
            Text(
                text = uiText(R.string.ui_checkout_rounding, "amount" to (if (rounding > 0L) "+" else "") + formatCents(rounding)),
                style = t.label,
                color = c.textSecondary,
                textAlign = TextAlign.End,
                modifier = Modifier.fillMaxWidth().testTag("checkout_rest_rounding"),
            )
        }
        if (state.eftBlocked) {
            Text(
                text = uiText(R.string.ui_eft_blocking),
                style = t.body.copy(fontWeight = t.weightBold),
                color = c.accentDanger,
                modifier = Modifier.fillMaxWidth().testTag("checkout_eft_blocking"),
            )
        }
        state.error?.let {
            Text(
                text = it,
                style = t.body.copy(fontWeight = t.weightBold),
                color = c.accentDanger,
                modifier = Modifier.fillMaxWidth().testTag("checkout_error"),
            )
        }
        if (!state.canTakePayment) {
            Text(
                text = uiText(R.string.ui_checkout_no_payment),
                style = t.body,
                color = c.accentWarning,
                modifier = Modifier.testTag("checkout_no_rights"),
            )
        }
        if (state.separateAllowed) {
            PiliButton(
                text = uiText(R.string.ui_checkout_bill_separate),
                onClick = callbacks.onSeparateBill,
                variant = PiliButtonVariant.Secondary,
                modifier = Modifier.fillMaxWidth().height(SecondaryHeight).testTag("checkout_bill_separate"),
            )
        }
        FootActions(state, callbacks)
    }
}

/**
 * "Retour à la commande" is always there (UX audit P4); "Annuler les parts" is a separate secondary button, shown once
 * a part was typed by hand (a card the terminal charged stays). With it the two secondary buttons share a row above the
 * validate button, as in the Vue view.
 */
@Composable
private fun FootActions(
    state: CheckoutUiState,
    callbacks: CheckoutCallbacks,
) {
    val spacing = PiliTheme.dimens.spaceMd
    val back: @Composable (Modifier) -> Unit = { modifier ->
        PiliButton(
            text = if (state.bill != null) uiText(R.string.ui_checkout_bill_cancel) else vueText("back_to_order"),
            onClick = callbacks.onBack,
            variant = PiliButtonVariant.Secondary,
            modifier = modifier.testTag("checkout_back"),
        )
    }
    if (state.taken.any { !it.locked }) {
        Column(verticalArrangement = Arrangement.spacedBy(spacing)) {
            Row(horizontalArrangement = Arrangement.spacedBy(spacing)) {
                PiliButton(
                    text = vueText("clear_payments"),
                    onClick = callbacks.onClearParts,
                    variant = PiliButtonVariant.Secondary,
                    modifier = Modifier.weight(1f).height(SecondaryHeight).testTag("checkout_clear_parts"),
                )
                back(Modifier.weight(1f).height(SecondaryHeight))
            }
            ValidateButton(state, callbacks.onValidate, Modifier.fillMaxWidth())
        }
    } else {
        Row(horizontalArrangement = Arrangement.spacedBy(spacing)) {
            back(Modifier.weight(1f).height(ActionHeight))
            ValidateButton(state, callbacks.onValidate, Modifier.weight(2f))
        }
    }
}

/** A part taken: for a card the terminal charged, its brand and the "Accepte" badge (the part is locked). */
@Composable
private fun TakenRow(
    index: Int,
    part: TakenPart,
) {
    val c = PiliTheme.colors
    val d = PiliTheme.dimens
    val t = PiliTheme.typography
    val partName = vueText("part_n", "n" to (index + 1))
    val value = uiText(R.string.ui_checkout_paid_part, "amount" to formatCents(part.cents))
    if (!part.locked) {
        val change =
            if (part.method == PaymentMethod.CASH && part.changeCents > 0L) {
                " · " + vueText("part_cash_detail", "given" to formatCents(part.givenCents), "change" to formatCents(part.changeCents))
            } else {
                ""
            }
        val method = methodLabel(part.displayMethod) + (part.codeMasked?.let { " · $it" } ?: "") + change
        val label = uiText(R.string.ui_checkout_part_label, "part" to partName, "method" to method)
        FootRow(label, value, "checkout_part_$index")
        return
    }
    val method = methodLabel(part.displayMethod)
    val label =
        part.brand?.let { uiText(R.string.ui_eft_locked_part, "part" to partName, "method" to method, "brand" to it) }
            ?: uiText(R.string.ui_checkout_part_label, "part" to partName, "method" to method)
    Row(
        Modifier.fillMaxWidth().testTag("checkout_part_locked_$index"),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(d.spaceSm), verticalAlignment = Alignment.CenterVertically) {
            Text(label, style = t.body.copy(fontWeight = t.weightBold), color = c.textSecondary)
            Text(
                text = uiText(R.string.ui_eft_approved),
                style = t.label.copy(fontWeight = t.weightBold),
                color = c.textOnAccent,
                modifier =
                    Modifier
                        .background(c.accentSuccess, RoundedCornerShape(d.radiusSm))
                        .padding(horizontal = d.spaceSm, vertical = d.spaceXs)
                        .testTag("checkout_part_eft_$index"),
            )
        }
        Text(value, style = t.price, color = c.textPrimary, modifier = Modifier.testTag("checkout_part_$index"))
    }
}

/** A card payment still waiting for the terminal's answer, with "Verifier" (the sale is blocked until it is checked). */
@Composable
private fun OpenPaymentRow(
    payment: EftPayment,
    onVerify: (EftPayment) -> Unit,
) {
    val c = PiliTheme.colors
    val t = PiliTheme.typography
    Row(
        Modifier.fillMaxWidth().testTag("checkout_eft_open_${payment.id}"),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = "${methodLabel(PaymentMethod.CARD)} · ${formatEuro(payment.amountCents)} · ${uiText(R.string.ui_eft_unknown_row)}",
            style = t.body.copy(fontWeight = t.weightBold),
            color = c.accentWarning,
            modifier = Modifier.weight(1f),
        )
        PiliButton(
            text = uiText(R.string.ui_eft_check),
            onClick = { onVerify(payment) },
            modifier = Modifier.height(QuickHeight).testTag("checkout_eft_verify_${payment.id}"),
        )
    }
}

@Composable
private fun FootRow(
    label: String,
    value: String,
    tag: String,
    emphasised: Boolean = false,
) {
    val t = PiliTheme.typography
    val style = if (emphasised) t.price.copy(fontSize = t.sizeXl) else t.price
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
        Text(label, style = t.body.copy(fontWeight = t.weightBold), color = PiliTheme.colors.textSecondary)
        Text(value, style = style, color = PiliTheme.colors.textPrimary, modifier = Modifier.testTag(tag))
    }
}

/**
 * What the primary button says it collects and how: "Encaisser 47,30 € en espèces", "Encaisser la part 2 · 15,77 €";
 * "Valider" when every part is taken and the sale only waits to be signed (`validateLabel` of the Vue view).
 */
@Composable
private fun validateLabel(state: CheckoutUiState): String {
    val amount = formatCents(state.collectCents)
    return when {
        state.amounts.allPaid -> vueText("validate")
        state.splitCount > 1 || state.dishMode -> vueText("collect_part", "n" to (state.partIndex + 1), "amount" to amount)
        else -> vueText(collectKey(state.method), "amount" to amount)
    }
}

private fun collectKey(method: PaymentMethod): String =
    when (method) {
        PaymentMethod.CASH -> "collect_cash"
        PaymentMethod.CARD -> "collect_card"
        PaymentMethod.GIFT_VOUCHER -> "collect_gift_voucher"
        else -> "collect_meal_voucher"
    }

@Composable
private fun ValidateButton(
    state: CheckoutUiState,
    onValidate: () -> Unit,
    modifier: Modifier,
) {
    PiliButton(
        onClick = onValidate,
        enabled = state.canValidate,
        modifier = modifier.height(ValidateHeight).testTag("checkout_validate"),
    ) {
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Text(
                text = validateLabel(state),
                style = PiliTheme.typography.body.copy(fontWeight = PiliTheme.typography.weightBold),
                modifier = Modifier.testTag("checkout_validate_label"),
            )
            if (state.showReceived) {
                Text(
                    text = vueText("received_amount", "amount" to formatCents(state.entryCents)),
                    style = PiliTheme.typography.label,
                    modifier = Modifier.testTag("checkout_validate_amount"),
                )
            }
        }
    }
}
