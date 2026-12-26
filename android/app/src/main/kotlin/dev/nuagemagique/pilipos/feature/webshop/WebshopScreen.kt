package dev.nuagemagique.pilipos.feature.webshop

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.viewmodel.compose.viewModel
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.feature.checkout.CheckoutRoutes
import dev.nuagemagique.pilipos.nav.AppNavigator
import dev.nuagemagique.pilipos.ui.di.rememberEntryPoint
import dev.nuagemagique.pilipos.ui.eft.EftOverlayHost
import dev.nuagemagique.pilipos.ui.scaffold.HeaderArea
import dev.nuagemagique.pilipos.ui.scaffold.PosScaffold
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.WebshopOrderSummary
import java.time.Instant

private val AlarmTextSize = 26.sp

/** Everything the operator can do on the webshop screen. */
@Suppress("LongParameterList") // One callback per button of the board; a holder class would only rename them.
internal data class WebshopCallbacks(
    val onPrimary: (WebshopOrderSummary) -> Unit = {},
    val onReject: (WebshopOrderSummary) -> Unit = {},
    val onResync: (WebshopOrderSummary) -> Unit = {},
    val onCollectCard: (WebshopOrderSummary) -> Unit = {},
    val onDelay: (WebshopOrderSummary) -> Unit = {},
    val onReprint: (WebshopOrderSummary) -> Unit = {},
    val onPrintKitchen: () -> Unit = {},
    val onPrintCustomer: () -> Unit = {},
    val onToggleDone: () -> Unit = {},
    /** A tap the screen handled by itself moved the cards: a list was folded, a column scrolled. */
    val onBoardMoved: () -> Unit = {},
    val onPickRejectReason: (RejectReason) -> Unit = {},
    val onConfirmReject: () -> Unit = {},
    val onConfirmRefund: () -> Unit = {},
    val onDelayMinutes: (Long) -> Unit = {},
    val onPickMinutes: (WebshopOrderSummary, Long) -> Unit = { _, _ -> },
    /** The red line of a card whose kitchen ticket did not come out. */
    val onPrintMissing: (WebshopOrderSummary) -> Unit = {},
    val onCancel: (WebshopOrderSummary) -> Unit = {},
    val onPickCancelReason: (CancelReason) -> Unit = {},
    val onConfirmCancel: () -> Unit = {},
    val onCancelPin: suspend (String) -> Unit = {},
    val describeError: (Throwable) -> String = { it.message.orEmpty() },
    val onCancelDone: () -> Unit = {},
    val onDismissDialog: () -> Unit = {},
)

/**
 * The online orders route (`WebshopOrdersView.vue`): builds [WebshopViewModel] from the application graph and draws
 * [WebshopContent] in the staff scaffold, with the dialogs in its overlay slot (inside the window, PD214). It does
 * not navigate when it starts and does not redirect without a user (PD205). The list is read each time the screen
 * comes to the front. The root carries the tag `placeholder_webshop` (PD204: the tag means "feature root").
 */
@Composable
internal fun WebshopRoute(navigator: AppNavigator) {
    val entry = rememberEntryPoint<WebshopEntryPoint>()
    val model = viewModel { WebshopViewModel(entry) }
    val state by model.state.collectAsState()
    LaunchedEffect(model) { model.runClock() }
    LaunchedEffect(model) {
        model.effects.collect {
            when (it) {
                is WebshopEffect.OpenCheckout -> navigator.navigate(CheckoutRoutes.checkoutOnline(it.orderId, it.card))
            }
        }
    }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { model.refresh() }
    val callbacks =
        WebshopCallbacks(
            onPrimary = model::primary,
            onReject = model::askReject,
            onResync = model::resync,
            onCollectCard = model::collectCard,
            onDelay = model::askDelay,
            onReprint = model::askReprint,
            onPrintKitchen = model::printKitchen,
            onPrintCustomer = model::printCustomer,
            onToggleDone = model::toggleDone,
            onBoardMoved = model::boardMoved,
            onPickRejectReason = model::pickRejectReason,
            onConfirmReject = model::confirmReject,
            onConfirmRefund = model::confirmRefund,
            onDelayMinutes = model::delayOrder,
            onPickMinutes = model::pickMinutes,
            onPrintMissing = model::printMissingKitchen,
            onCancel = model::askCancel,
            onPickCancelReason = model::pickCancelReason,
            onConfirmCancel = model::confirmCancel,
            onCancelPin = model::cancelWithPin,
            describeError = model::describe,
            onCancelDone = model::cancelDone,
            onDismissDialog = model::dismissDialog,
        )
    PosScaffold(
        area = HeaderArea.WEBSHOP,
        navigator = navigator,
        modifier = Modifier.testTag("placeholder_webshop"),
        overlay = {
            WebshopDialogs(state, callbacks)
            EftOverlayHost(entry.eft())
        },
    ) {
        WebshopContent(state, callbacks)
    }
}

/**
 * The online orders screen, stateless: the stale alarm, the loading or error line and the board of three columns
 * (new, in the kitchen, ready or finished), laid out for 1920 x 1080 dp. Without a user, and while HubRise is off, it
 * shows an empty state instead. Test tags: `webshop_empty` (no user), `webshop_off`, `webshop_link` (pili-api does not
 * answer), `webshop_alarm`, `webshop_message`,
 * `webshop_board`, `webshop_board_empty` (no order in any of the three columns), `webshop_col_<stage>` (`new`, `kitchen`,
 * `ready`, `done`), `_count`, `_empty`, `_above` (a more urgent order out of sight), `webshop_done_toggle`.
 */
@Composable
internal fun WebshopContent(
    state: WebshopUiState,
    callbacks: WebshopCallbacks,
    modifier: Modifier = Modifier,
) {
    when {
        !state.signedIn -> EmptyState(uiText(R.string.ui_webshop_signed_out), "webshop_empty", modifier)
        !state.hubriseVisible -> EmptyState(uiText(R.string.ui_webshop_hubrise_off), "webshop_off", modifier)
        else -> Board(state, callbacks, modifier)
    }
}

@Composable
private fun EmptyState(
    text: String,
    tag: String,
    modifier: Modifier,
) {
    Box(modifier.fillMaxSize().background(PiliTheme.colors.bgPrimary).testTag(tag), contentAlignment = Alignment.Center) {
        Text(text, style = PiliTheme.typography.title, color = PiliTheme.colors.textSecondary, textAlign = TextAlign.Center)
    }
}

@Composable
private fun Board(
    state: WebshopUiState,
    callbacks: WebshopCallbacks,
    modifier: Modifier,
) {
    val d = PiliTheme.dimens
    val grouped = WebshopRules.byStage(state.orders)
    val late = state.orders.count { WebshopRules.isLate(it, state.now) }
    Column(modifier.fillMaxSize().background(PiliTheme.colors.bgPrimary)) {
        state.link?.let { Alarm(linkText(it, state.now), "webshop_link") }
        if (late > 0) Alarm(if (late == 1) vueText("online_late_one") else vueText("online_late_many", "count" to late), "webshop_alarm")
        Message(state)
        val stages = listOf(Stage.NEW, Stage.KITCHEN, if (state.showDone) Stage.DONE else Stage.READY)
        val empty = stages.all { grouped[it].orEmpty().isEmpty() }
        Box(Modifier.weight(1f).fillMaxWidth()) {
            Row(
                modifier = Modifier.fillMaxSize().padding(d.spaceMd).testTag("webshop_board"),
                horizontalArrangement = Arrangement.spacedBy(d.spaceMd),
            ) {
                stages.forEach { stage ->
                    val orders = grouped[stage].orEmpty()
                    // Its own scroll for each column: the finished orders take the place of the ready ones.
                    key(stage) {
                        StageColumn(stage, orders, grouped[Stage.DONE].orEmpty().size, !empty, state, callbacks, Modifier.weight(1f))
                    }
                }
            }
            // One message for the whole board; none while the list is not known (the line above says why).
            if (empty && !state.loading && state.error == null) {
                EmptyText(Modifier.align(Alignment.Center).testTag("webshop_board_empty"))
            }
        }
    }
}

@Composable
private fun linkText(
    problem: LinkProblem,
    now: Instant,
): String =
    when (problem) {
        LinkProblem.Refused -> uiText(R.string.ui_webshop_link_refused)
        is LinkProblem.Down ->
            problem.since?.let { uiText(R.string.ui_webshop_link_down, "time" to WebshopRules.clock(it, now)) }
                ?: uiText(R.string.ui_webshop_link_never)
    }

@Composable
private fun Alarm(
    text: String,
    tag: String,
) {
    val c = PiliTheme.colors
    val d = PiliTheme.dimens
    Text(
        text = text,
        style = PiliTheme.typography.body.copy(fontSize = AlarmTextSize, fontWeight = PiliTheme.typography.weightBold),
        color = c.textOnAccent,
        modifier =
            Modifier
                .padding(start = d.spaceMd, end = d.spaceMd, top = d.spaceMd)
                .fillMaxWidth()
                .background(c.accentDanger, RoundedCornerShape(d.radiusSm))
                .padding(horizontal = d.spaceMd, vertical = 12.dp)
                .testTag(tag),
    )
}

/** The loading line (first load) or the last failure. */
@Composable
private fun Message(state: WebshopUiState) {
    val c = PiliTheme.colors
    val text: String
    val color: Color
    when {
        state.loading && state.orders.isEmpty() -> {
            text = vueText("webshop_loading")
            color = c.textSecondary
        }
        state.error != null -> {
            text = state.error
            color = c.accentDanger
        }
        else -> return
    }
    Text(
        text = text,
        style = PiliTheme.typography.body.copy(fontSize = PiliTheme.typography.sizeLg),
        color = color,
        modifier =
            Modifier.padding(
                start = PiliTheme.dimens.spaceMd,
                end = PiliTheme.dimens.spaceMd,
                top = PiliTheme.dimens.spaceMd,
            ).testTag("webshop_message"),
    )
}
