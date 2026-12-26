package dev.nuagemagique.pilipos.feature.checkout

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.viewmodel.compose.viewModel
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.feature.order.OrderRoutes
import dev.nuagemagique.pilipos.feature.tables.TablesRoutes
import dev.nuagemagique.pilipos.feature.webshop.WebshopRoutes
import dev.nuagemagique.pilipos.nav.AppNavigator
import dev.nuagemagique.pilipos.ui.components.DeliveryOutcomePanel
import dev.nuagemagique.pilipos.ui.components.NumPadKey
import dev.nuagemagique.pilipos.ui.components.NumberKeypad
import dev.nuagemagique.pilipos.ui.components.NumberKeypadSpec
import dev.nuagemagique.pilipos.ui.components.PiliButton
import dev.nuagemagique.pilipos.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.ui.components.TicketMediumKeypad
import dev.nuagemagique.pilipos.ui.components.TicketMediumPickerState
import dev.nuagemagique.pilipos.ui.components.defaultDeliveryOutcomeTexts
import dev.nuagemagique.pilipos.ui.components.defaultEmailKeypadTexts
import dev.nuagemagique.pilipos.ui.components.rememberTicketMediumPickerState
import dev.nuagemagique.pilipos.ui.di.rememberEntryPoint
import dev.nuagemagique.pilipos.ui.eft.EftOverlayHost
import dev.nuagemagique.pilipos.ui.format.formatEuro
import dev.nuagemagique.pilipos.ui.scaffold.HeaderArea
import dev.nuagemagique.pilipos.ui.scaffold.PosScaffold
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.EftPayment
import uniffi.pos_ffi.PaymentMethod
import uniffi.pos_ffi.SlipOutcome

private val DoneBadge = 96.dp
private val DoneCardMaxWidth = 720.dp
private val DoneButtonHeight = 72.dp
private val SpinnerSize = 64.dp
private val ChangeFontSize = 72.sp

/** Everything the operator can do on the checkout screen. */
internal data class CheckoutCallbacks(
    val onMethod: (PaymentMethod) -> Unit = {},
    val onSplit: (Int) -> Unit = {},
    /** "Autre": open the pad for any number of equal parts. */
    val onSplitOther: () -> Unit = {},
    /** The pad of "Autre" gave a number of equal parts. */
    val onSplitOtherConfirm: (Int) -> Unit = {},
    /** The pad of "Autre" was closed. */
    val onSplitOtherCancel: () -> Unit = {},
    /** "Par plats": split the bill by dishes. */
    val onSplitDishes: () -> Unit = {},
    /** A tap on a dish of the list: every unit left is checked, or none. */
    val onDishToggle: (Long) -> Unit = {},
    /** The minus (-1) and plus (+1) of a dish of several units. */
    val onDishStep: (Long, Int) -> Unit = { _, _ -> },
    /** "Ticket séparé pour cette part": the units checked get a bill and a VAT ticket of their own. */
    val onSeparateBill: () -> Unit = {},
    val onKey: (NumPadKey) -> Unit = {},
    val onExact: () -> Unit = {},
    val onQuick: (Long) -> Unit = {},
    val onClearParts: () -> Unit = {},
    val onBack: () -> Unit = {},
    val onValidate: () -> Unit = {},
    val onFinish: () -> Unit = {},
    val onNewTakeaway: () -> Unit = {},
    val onPaper: () -> Unit = {},
    val onCardManual: (Boolean) -> Unit = {},
    val onVerify: (EftPayment) -> Unit = {},
    /** A key of the code pad of the gift voucher dialog. */
    val onVoucherKey: (NumPadKey) -> Unit = {},
    /** "Chercher": look the typed code up. */
    val onVoucherLookup: () -> Unit = {},
    /** "Utiliser ce bon": the voucher found pays its part. */
    val onVoucherApply: () -> Unit = {},
    /** The gift voucher dialog was closed without a voucher. */
    val onVoucherCancel: () -> Unit = {},
    val onPrintMissing: suspend (fiscalEventId: Long) -> Boolean = { false },
)

/**
 * The checkout route (`CheckoutView.vue`): builds [CheckoutViewModel] from the application graph and draws
 * [CheckoutContent] in the staff scaffold. It does not navigate when it starts and does not redirect without an
 * order (PD205): with no matching order it asks the order store for the route's order once the engine is ready,
 * and shows an empty state meanwhile. It leaves only after the operator pressed back or finish. The root carries
 * the tag `placeholder_checkout` (PD204: the tag means "feature root"). Dialogs (the e-mail keypad) are drawn in
 * the scaffold's overlay, inside the window (PD214).
 */
@Composable
internal fun CheckoutRoute(
    navigator: AppNavigator,
    orderId: Long,
    online: Boolean = false,
    startOnCard: Boolean = false,
    startOnDishes: Boolean = false,
) {
    val entry = rememberEntryPoint<CheckoutEntryPoint>()
    val model =
        viewModel(key = "checkout_${orderId}_$online") { CheckoutViewModel(entry, orderId, online, startOnCard, startOnDishes) }
    val state by model.state.collectAsState()
    val picker = rememberTicketMediumPickerState()
    LaunchedEffect(model) {
        model.effects.collect {
            when (it) {
                is CheckoutEffect.BackToOrder -> navigator.navigate(OrderRoutes.order(it.orderId))
                is CheckoutEffect.OpenBill -> navigator.navigate(CheckoutRoutes.checkout(it.orderId))
                is CheckoutEffect.NextBill -> navigator.navigate(CheckoutRoutes.checkoutDishes(it.tableOrderId))
                CheckoutEffect.NewOrder -> navigator.navigate(TablesRoutes.TABLES)
                CheckoutEffect.BackToBoard, CheckoutEffect.BoardAfterSale -> navigator.navigate(WebshopRoutes.WEBSHOP)
            }
        }
    }
    val callbacks = remember(model) { callbacksOf(model) }
    PosScaffold(
        area = HeaderArea.CHECKOUT,
        navigator = navigator,
        modifier = Modifier.testTag("placeholder_checkout"),
        // While the sale is being signed the screen may not be left (review P10): Back is swallowed.
        canLeave = state.step != CheckoutStep.PROCESSING,
        overlay = {
            TicketMediumKeypad(
                state = picker,
                texts = defaultEmailKeypadTexts(),
                onEmail = model::chooseDeliveryEmail,
                onPaper = model::chooseDeliveryPaper,
            )
            EftOverlayHost(entry.eft())
            CheckoutDialogs(state, callbacks)
        },
    ) {
        CheckoutContent(state, callbacks, picker)
    }
}

/** The screen's callbacks, each one a method of [model]. */
private fun callbacksOf(model: CheckoutViewModel) =
    CheckoutCallbacks(
        onMethod = model::selectMethod,
        onSplit = model::selectSplit,
        onSplitOther = model::openOtherSplit,
        onSplitOtherConfirm = model::confirmOtherSplit,
        onSplitOtherCancel = model::closeOtherSplit,
        onSplitDishes = model::selectDishes,
        onDishToggle = model::toggleDish,
        onDishStep = model::stepDish,
        onSeparateBill = model::startSeparateBill,
        onKey = model::pressKey,
        onExact = model::setExact,
        onQuick = model::setQuickAmount,
        onClearParts = model::clearParts,
        onBack = model::back,
        onValidate = model::validate,
        onFinish = model::finish,
        onNewTakeaway = model::newTakeaway,
        onPaper = model::chooseDeliveryPaper,
        onCardManual = model::setCardManual,
        onVerify = model::verifyOpen,
        onVoucherKey = model::voucherKey,
        onVoucherLookup = model::lookupVoucher,
        onVoucherApply = model::applyVoucher,
        onVoucherCancel = model::closeVoucher,
        onPrintMissing = model::printMissingOriginal,
    )

/**
 * The checkout screen, stateless, laid out for 1920 x 1080 dp: the payment panel (methods, split, entry, ticket
 * medium) on the left and the recap of the order with the total, the parts taken, what is left and the validate
 * button on the right, as `CheckoutView.vue`. The processing step shows a spinner and the done step the sale
 * summary with the delivery outcome. Without an order in the pay step it shows an empty state. Test tags:
 * `checkout_empty`, `checkout_pay`, `checkout_processing`, `checkout_done`, and those of the panels.
 */
@Composable
internal fun CheckoutContent(
    state: CheckoutUiState,
    callbacks: CheckoutCallbacks,
    picker: TicketMediumPickerState = rememberTicketMediumPickerState(),
    modifier: Modifier = Modifier,
) {
    when {
        state.step == CheckoutStep.PROCESSING -> ProcessingStep(modifier)
        state.step == CheckoutStep.DONE && state.done != null -> DoneStep(state, state.done, callbacks, modifier)
        !state.hasOrder -> EmptyStep(modifier)
        else ->
            Row(modifier.fillMaxSize().background(PiliTheme.colors.bgPrimary).testTag("checkout_pay")) {
                PayPanel(state, callbacks, picker, Modifier.weight(1f).fillMaxHeight())
                SummaryPanel(state, callbacks, Modifier.width(PiliTheme.dimens.cartWidth).fillMaxHeight())
            }
    }
}

/** The dialogs of the pay step, drawn in the scaffold's overlay: the gift voucher code and the pad of "Autre". */
@Composable
internal fun CheckoutDialogs(
    state: CheckoutUiState,
    callbacks: CheckoutCallbacks,
) {
    state.voucher?.let { GiftVoucherDialog(it, state.amounts.restCents, callbacks) }
    if (state.otherSplitOpen) {
        NumberKeypad(
            spec =
                NumberKeypadSpec(
                    tag = "checkout_other",
                    title = vueText("split_other_title"),
                    initial = state.coversSplit?.toString().orEmpty(),
                    maxDigits = 2,
                    min = SPLIT_OTHER_MIN.toLong(),
                    max = SPLIT_OTHER_MAX.toLong(),
                ),
            onConfirm = { callbacks.onSplitOtherConfirm(it.toIntOrNull() ?: 0) },
            onCancel = callbacks.onSplitOtherCancel,
        )
    }
}

@Composable
private fun EmptyStep(modifier: Modifier) {
    Box(modifier.fillMaxSize().background(PiliTheme.colors.bgPrimary).testTag("checkout_empty"), contentAlignment = Alignment.Center) {
        Text(
            text = uiText(R.string.ui_checkout_no_order),
            style = PiliTheme.typography.title,
            color = PiliTheme.colors.textSecondary,
            textAlign = TextAlign.Center,
        )
    }
}

@Composable
private fun ProcessingStep(modifier: Modifier) {
    val d = PiliTheme.dimens
    Box(modifier.fillMaxSize().background(PiliTheme.colors.bgPrimary).testTag("checkout_processing"), contentAlignment = Alignment.Center) {
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(d.spaceMd)) {
            CircularProgressIndicator(color = PiliTheme.colors.accentPrimary, modifier = Modifier.size(SpinnerSize))
            Text(vueText("processing_fdm"), style = PiliTheme.typography.title, color = PiliTheme.colors.textPrimary)
        }
    }
}

/** The done step: what was sold, the change, the FDM reference, how the ticket reached the customer, and finish. */
@Suppress("LongMethod") // One block per part of the done step, plus the takeaway shortcut.
@Composable
private fun DoneStep(
    state: CheckoutUiState,
    done: CheckoutDone,
    callbacks: CheckoutCallbacks,
    modifier: Modifier,
) {
    val c = PiliTheme.colors
    val d = PiliTheme.dimens
    val t = PiliTheme.typography
    // A tap anywhere leaves at once, unless the step holds something to read or decide (then only "Terminer" leaves).
    val tap = if (done.needsAttention) Modifier else Modifier.clickable(onClick = callbacks.onFinish)
    Box(modifier.fillMaxSize().background(c.bgPrimary).then(tap).testTag("checkout_done"), contentAlignment = Alignment.Center) {
        Column(
            modifier = Modifier.widthIn(max = DoneCardMaxWidth).fillMaxWidth(),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(d.spaceMd),
        ) {
            Box(Modifier.size(DoneBadge).background(c.accentSuccess, CircleShape), contentAlignment = Alignment.Center) {
                Text(
                    text = uiText(R.string.ui_checkout_done_ok),
                    style = t.title,
                    color = c.textOnAccent,
                    modifier = Modifier.testTag("checkout_done_ok"),
                )
            }
            if (done.changeCents > 0L) ChangeBanner(done)
            Receipt(done)
            if (!done.fdmConnected) {
                Text(
                    text = vueText("fdm_no_sig"),
                    style = t.body.copy(fontWeight = t.weightBold),
                    color = c.accentWarning,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.testTag("checkout_fdm_warning"),
                )
            }
            VoucherPrints(done)
            DeliveryOutcomePanel(
                outcome = done.delivery,
                texts = defaultDeliveryOutcomeTexts(done.delivery),
                canPrintMissing = state.canTakePayment,
                onPrintMissing = callbacks.onPrintMissing,
                fiscalEventId = done.fiscalEventId,
            )
            if (done.takeaway) {
                // At the counter the next customer is almost always another takeaway (UX review 2026-12-18 section 2.3).
                PiliButton(
                    text = uiText(R.string.ui_checkout_new_takeaway),
                    onClick = callbacks.onNewTakeaway,
                    modifier = Modifier.fillMaxWidth().height(DoneButtonHeight).testTag("checkout_new_takeaway"),
                )
            }
            PiliButton(
                text = if (state.bill != null) uiText(R.string.ui_checkout_bill_next) else vueText("finish"),
                onClick = callbacks.onFinish,
                variant = if (done.takeaway) PiliButtonVariant.Secondary else PiliButtonVariant.Primary,
                modifier = Modifier.fillMaxWidth().height(DoneButtonHeight).testTag("checkout_finish"),
            )
            if (!done.needsAttention) {
                Text(
                    // The change to hand back, or where it goes by itself: the same three places as `CheckoutViewModel.finish`.
                    text =
                        when {
                            done.holdsChange -> uiText(R.string.ui_checkout_change_tap)
                            state.online -> vueText("done_auto_return_online")
                            state.bill != null -> uiText(R.string.ui_checkout_bill_auto_next)
                            else -> vueText("done_auto_return")
                        },
                    style = t.body,
                    color = c.textSecondary,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.testTag("checkout_done_auto_return"),
                )
            }
        }
    }
}

/** The change to hand back, very large (`receipt-change` of the Vue view): the one figure read from afar. */
@Composable
private fun ChangeBanner(done: CheckoutDone) {
    val c = PiliTheme.colors
    val d = PiliTheme.dimens
    val t = PiliTheme.typography
    Row(
        modifier =
            Modifier
                .fillMaxWidth()
                .border(2.dp, c.accentSuccess, RoundedCornerShape(d.radiusLg))
                .padding(horizontal = d.spaceLg, vertical = d.spaceMd)
                .testTag("checkout_done_change_banner"),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(uiText(R.string.ui_checkout_change_due), style = t.title, color = c.accentSuccess)
        Text(
            text = formatEuro(done.changeCents),
            style = t.price.copy(fontSize = ChangeFontSize),
            color = c.accentSuccess,
            modifier = Modifier.testTag("checkout_done_change"),
        )
    }
}

/** What became of the gift voucher slips (`gv-prints`): the voucher sold, the balance left, or a slip to print again. */
@Composable
private fun VoucherPrints(done: CheckoutDone) {
    if (done.voucherPrints.isEmpty()) return
    val c = PiliTheme.colors
    val t = PiliTheme.typography
    Column(Modifier.testTag("checkout_voucher_prints"), horizontalAlignment = Alignment.CenterHorizontally) {
        done.voucherPrints.forEachIndexed { index, print ->
            val ok = print.outcome == SlipOutcome.PRINTED
            val text =
                when {
                    ok && print.kind == "balance" -> vueText("gv_print_balance_ok")
                    ok -> vueText("gv_print_voucher_ok")
                    print.outcome == SlipOutcome.NO_PRINTER -> vueText("gv_print_no_printer")
                    else -> vueText("gv_print_failed")
                }
            Text(
                text = text,
                style = t.body.copy(fontWeight = t.weightBold),
                color = if (ok) c.accentSuccess else c.accentDanger,
                textAlign = TextAlign.Center,
                modifier = Modifier.testTag("checkout_voucher_print_$index"),
            )
        }
    }
}

/** The mini receipt of the done step (`receipt-mini`). */
@Composable
private fun Receipt(done: CheckoutDone) {
    val c = PiliTheme.colors
    val d = PiliTheme.dimens
    val t = PiliTheme.typography
    Column(
        modifier =
            Modifier
                .fillMaxWidth()
                .background(c.bgSecondary, RoundedCornerShape(d.radiusLg))
                .border(1.dp, c.border, RoundedCornerShape(d.radiusLg))
                .padding(d.spaceLg)
                .testTag("checkout_receipt"),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(d.spaceSm),
    ) {
        done.ticketLabel?.let {
            Text(it, style = t.body, color = c.textSecondary, modifier = Modifier.testTag("checkout_receipt_label"))
        }
        Text(
            text = formatEuro(done.totalCents),
            style = t.price.copy(fontSize = t.sizeXl),
            color = c.textPrimary,
            modifier = Modifier.testTag("checkout_done_total"),
        )
        done.fdmId?.let {
            Text(
                text = uiText(R.string.ui_checkout_fdm_ref, "id" to it),
                style = t.figure.copy(fontSize = t.sizeSm),
                color = c.textSecondary,
                modifier = Modifier.testTag("checkout_done_fdm"),
            )
        }
    }
}
