package dev.nuagemagique.pilipos.waiter.feature.order

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ExpandLess
import androidx.compose.material.icons.outlined.ExpandMore
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.core.OrderView
import dev.nuagemagique.pilipos.waiter.core.TableView
import dev.nuagemagique.pilipos.waiter.data.MenuState
import dev.nuagemagique.pilipos.waiter.data.articles
import dev.nuagemagique.pilipos.waiter.i18n.txt
import dev.nuagemagique.pilipos.waiter.ui.components.CenterState
import dev.nuagemagique.pilipos.waiter.ui.components.CenterText
import dev.nuagemagique.pilipos.waiter.ui.components.Hairline
import dev.nuagemagique.pilipos.waiter.ui.format.formatEuro
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme

/** The lines of the order screen, between its header and its buttons. */
@Composable
internal fun ColumnScope.OrderBody(
    view: TableView,
    ui: OrderUi,
    rights: OrderRights,
    actions: OrderActions,
) {
    val mode = orderModeOf(view, ui.desk.sending)
    ui.desk.slip?.let { NoticeBox(null, txt(slipText(it)), txt(R.string.hh_send_understood), actions.onUnderstood) }
    when (mode) {
        OrderMode.EMPTY ->
            CenterState { CenterText(txt(if (view.stale) R.string.hh_err_offline else R.string.hh_order_empty), quiet = true) }
        OrderMode.DRAFT, OrderMode.SENDING, OrderMode.UNCONFIRMED -> {
            if (mode == OrderMode.UNCONFIRMED) {
                NoticeBox(txt(R.string.hh_send_unconfirmed_title), txt(R.string.hh_send_unconfirmed_text))
            } else {
                view.order?.let { SentFold(it, ui.menu) }
            }
            if (view.draft.lines.isNotEmpty()) DraftLines(view, mode == OrderMode.DRAFT && rights.open, actions)
        }
        OrderMode.PENDING, OrderMode.SENT -> {
            val pending = mode == OrderMode.PENDING
            if (pending) NoticeBox(txt(R.string.hh_send_pending_title), txt(R.string.hh_send_pending_text))
            view.order?.let { SentLines(it, ui.menu, pending) }
        }
    }
}

private val OrderView.articleCount: String get() = lines.sumOf { it.quantity }.toString()

/** The lines already on the till, folded in one row while there is something to send. */
@Composable
private fun ColumnScope.SentFold(
    order: OrderView,
    menu: MenuState,
) {
    if (order.lines.isEmpty()) return
    var open by rememberSaveable { mutableStateOf(false) }
    val colors = PiliTheme.colors
    val type = PiliTheme.typography
    Column(Modifier.background(colors.bgSecondary)) {
        Row(
            Modifier
                .fillMaxWidth()
                .height(56.dp)
                .clickable(role = Role.Button) { open = !open }
                .testTag("sent_fold")
                .padding(horizontal = 16.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                txt(if (order.unregistered) R.string.hh_order_on_pos else R.string.hh_order_sent, order.articleCount),
                modifier = Modifier.weight(1f),
                style = type.body.copy(fontSize = 15.sp, fontWeight = type.weightBold),
                color = colors.textSecondary,
            )
            Text(formatEuro(order.totalCents), style = type.price.copy(fontSize = 17.sp), color = colors.textPrimary)
            Icon(
                if (open) Icons.Outlined.ExpandLess else Icons.Outlined.ExpandMore,
                contentDescription = null,
                tint = colors.textSecondary,
            )
        }
        Hairline()
    }
    if (open) LazyColumn(Modifier.weight(1f)) { sentLines(order, menu, order.unregistered) }
}

/** The lines on the till; touching them does nothing, they are corrected there. */
@Composable
private fun ColumnScope.SentLines(
    order: OrderView,
    menu: MenuState,
    pending: Boolean,
) {
    LazyColumn(Modifier.weight(1f).testTag("sent")) {
        item {
            SectionTitle(txt(if (pending) R.string.hh_order_on_pos else R.string.hh_order_sent, order.articleCount))
        }
        sentLines(order, menu, pending)
        if (!pending) {
            item {
                Text(
                    txt(R.string.hh_order_sent_edit),
                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
                    style = PiliTheme.typography.body.copy(fontSize = 16.sp, lineHeight = 22.sp),
                    color = PiliTheme.colors.textSecondary,
                )
            }
        }
    }
}

private fun LazyListScope.sentLines(
    order: OrderView,
    menu: MenuState,
    pending: Boolean,
) = items(order.lines, key = { it.lineId }) { SentLineRow(it, menu.entries[it.productId], signed = !pending) }

/** The draft, at the bottom within reach of the thumb; the newest line is open. */
@Composable
private fun ColumnScope.DraftLines(
    view: TableView,
    editable: Boolean,
    actions: OrderActions,
) {
    val draft = view.draft
    // Null follows the newest line; a tap chooses another one, or closes it.
    var chosen by rememberSaveable { mutableStateOf<String?>(null) }
    val open = if (editable) chosen ?: draft.lines.lastOrNull()?.key else null
    Column(Modifier.weight(1f), verticalArrangement = Arrangement.Bottom) {
        SectionTitle(
            txt(R.string.hh_order_to_send, draft.articles.toString()),
            waiting = true,
            action = if (editable) txt(R.string.hh_order_clear) else null,
            onAction = actions.onClear,
        )
        LazyColumn(Modifier.weight(1f, fill = false).testTag("draft")) {
            // The newest first: it is the one to check.
            items(draft.lines.asReversed(), key = { it.key }) { line ->
                DraftLineRow(line, line.key == open, editable, { chosen = if (line.key == open) "" else line.key }, actions)
            }
        }
    }
}

/** The title of a group of lines. */
@Composable
private fun SectionTitle(
    text: String,
    waiting: Boolean = false,
    action: String? = null,
    onAction: () -> Unit = {},
) {
    val colors = PiliTheme.colors
    val type = PiliTheme.typography
    val style = type.body.copy(fontSize = 15.sp, fontWeight = type.weightBold)
    Row(
        Modifier.fillMaxWidth().height(if (waiting) 48.dp else 40.dp).padding(start = 16.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(text, style = style, color = if (waiting) colors.accentWarning else colors.textSecondary)
        if (action != null) {
            Text(
                action,
                modifier =
                    Modifier
                        .clickable(role = Role.Button, onClick = onAction)
                        .testTag("clear")
                        .padding(horizontal = 16.dp, vertical = 13.dp),
                style = style,
                color = colors.textPrimary,
            )
        }
    }
}
