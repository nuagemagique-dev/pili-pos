package dev.nuagemagique.pilipos.feature.webshop

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import kotlinx.coroutines.launch
import uniffi.pos_ffi.WebshopOrderSummary

private val DotSize = 16.dp
private val ColumnHeadHeight = 64.dp
private val ToggleHeight = 56.dp
private val CountTextSize = 26.sp
private val EmptyTextSize = 24.sp

/** One column of the board: its head and its cards. */
@Composable
internal fun StageColumn(
    stage: Stage,
    orders: List<WebshopOrderSummary>,
    doneCount: Int,
    showEmpty: Boolean,
    state: WebshopUiState,
    callbacks: WebshopCallbacks,
    modifier: Modifier,
) {
    val tag = "webshop_col_" + stage.name.lowercase()
    Column(modifier.testTag(tag), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        ColumnHead(stage, orders.size, doneCount, state.showDone, callbacks.onToggleDone, tag)
        ColumnCards(orders, announce = stage != Stage.DONE, showEmpty, state, callbacks, tag, Modifier.weight(1f).fillMaxWidth())
    }
}

/** The cards of a column and, when it [announce]s them, the notice of the orders that landed above its visible part. */
@Composable
private fun ColumnCards(
    orders: List<WebshopOrderSummary>,
    announce: Boolean,
    showEmpty: Boolean,
    state: WebshopUiState,
    callbacks: WebshopCallbacks,
    tag: String,
    modifier: Modifier,
) {
    val scope = rememberCoroutineScope()
    val scroll = rememberColumnScroll(orders.map { it.id })
    Box(modifier) {
        LazyColumn(
            state = scroll.list,
            modifier = Modifier.fillMaxSize(),
            verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm + 4.dp),
        ) {
            if (orders.isEmpty() && showEmpty) {
                item { EmptyText(Modifier.padding(PiliTheme.dimens.spaceSm).testTag("${tag}_empty")) }
            }
            items(orders, key = { it.id }) { order ->
                val context =
                    CardContext(
                        now = state.now,
                        isManager = state.isManager,
                        busy = order.id in state.busy,
                        canTakePayment = state.canTakePayment,
                        minutes = state.minutes[order.id],
                    )
                WebshopCard(order, context, callbacks)
            }
        }
        val above by remember(scroll) { derivedStateOf { scroll.unseenAbove } }
        if (announce && above.isNotEmpty()) {
            AboveNotice(
                count = above.size,
                onClick = {
                    callbacks.onBoardMoved()
                    scope.launch { scroll.list.animateScrollToItem(above.first()) }
                },
                modifier = Modifier.align(Alignment.TopCenter).testTag("${tag}_above"),
            )
        }
    }
}

@Composable
private fun ColumnHead(
    stage: Stage,
    count: Int,
    doneCount: Int,
    showDone: Boolean,
    onToggleDone: () -> Unit,
    tag: String,
) {
    val c = PiliTheme.colors
    val t = PiliTheme.typography
    val (titleKey, dot) =
        when (stage) {
            Stage.NEW -> "webshop_col_new" to c.accentWarning
            Stage.KITCHEN -> "webshop_col_kitchen" to c.accentInfo
            Stage.READY -> "webshop_col_ready" to c.accentSuccess
            Stage.DONE -> "webshop_filter_done" to c.textSecondary
        }
    Row(
        modifier = Modifier.fillMaxWidth().padding(horizontal = 4.dp).height(ColumnHeadHeight),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(DotSize).background(dot, CircleShape))
        Text(vueText(titleKey), style = t.title, color = c.textPrimary)
        Text(
            text = count.toString(),
            style = t.price.copy(fontSize = CountTextSize),
            color = c.textSecondary,
            modifier = Modifier.testTag("${tag}_count"),
        )
        Box(Modifier.weight(1f))
        if (stage == Stage.READY || stage == Stage.DONE) DoneToggle(doneCount, showDone, onToggleDone)
    }
}

/** The "Terminees" button of the third column head: shows the finished orders in place of the ready ones. */
@Composable
private fun DoneToggle(
    doneCount: Int,
    active: Boolean,
    onClick: () -> Unit,
) {
    val c = PiliTheme.colors
    val t = PiliTheme.typography
    Box(
        modifier =
            Modifier
                .heightIn(min = ToggleHeight)
                .background(if (active) c.selectedBg else c.bgSurface, RoundedCornerShape(PiliTheme.dimens.radiusMd))
                .clickable(role = Role.Button, onClick = onClick)
                .padding(horizontal = 18.dp)
                .testTag("webshop_done_toggle"),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = vueText("webshop_filter_done") + " · " + doneCount,
            style = t.label.copy(fontSize = t.sizePrice),
            color = if (active) c.selectedFg else c.textPrimary,
        )
    }
}

/** What an empty column, or an empty board, says. */
@Composable
internal fun EmptyText(modifier: Modifier) {
    Text(
        text = vueText("webshop_empty"),
        style = PiliTheme.typography.body.copy(fontSize = EmptyTextSize),
        color = PiliTheme.colors.textSecondary,
        modifier = modifier,
    )
}
