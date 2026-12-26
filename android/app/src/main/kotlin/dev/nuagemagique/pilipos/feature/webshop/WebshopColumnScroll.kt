package dev.nuagemagique.pilipos.feature.webshop

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowUpward
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme

private val NoticeHeight = 64.dp
private val NoticeIcon = 28.dp

/** A card counts as seen, and as on screen, while no more than this of its top is cut off: its time still shows. */
private val HiddenTop = 32.dp

private val SeenSaver = Saver<MutableState<Set<Long>>, LongArray>({ it.value.toLongArray() }, { mutableStateOf(it.toSet()) })

/**
 * The scroll of one column. A list keeps the card it shows in place when another lands above it, even at its very
 * top, so an urgent order could arrive out of sight (seen on the till, 2026-12-25). Here a column at its top stays
 * at its top, and one that is scrolled down does not move but knows which orders above were never on screen.
 */
internal class ColumnScroll(
    /** The state of the list. */
    val list: LazyListState,
    private val seenState: MutableState<Set<Long>>,
    private val hiddenTopPx: Int,
) {
    private var seen by seenState
    private var ids by mutableStateOf(emptyList<Long>())

    /** The place in the list of the orders above the visible part that were never on screen. */
    val unseenAbove: List<Int>
        get() {
            val cut = if (list.firstVisibleItemScrollOffset > hiddenTopPx) 1 else 0
            return ids.take(list.firstVisibleItemIndex + cut).indices.filter { ids[it] !in seen }
        }

    /** The column now lists [now]; called before the list is measured with it. */
    fun update(now: List<Long>) {
        if (now == ids) return
        val atTop = list.firstVisibleItemIndex == 0 && list.firstVisibleItemScrollOffset == 0
        if (atTop) list.requestScrollToItem(0)
        ids = now
        // An order that comes back to the column later is new to it again.
        seen = seen.intersect(now.toSet())
    }

    /** Notes the cards on screen as seen, until cancelled. */
    suspend fun watch() {
        snapshotFlow { list.layoutInfo.visibleItemsInfo.filter { it.offset >= -hiddenTopPx }.mapNotNull { it.key as? Long } }
            .collect { seen = seen + it }
    }
}

/** The [ColumnScroll] of a column that lists the orders [ids]. */
@Composable
internal fun rememberColumnScroll(ids: List<Long>): ColumnScroll {
    val list = rememberLazyListState()
    val seen = rememberSaveable(saver = SeenSaver) { mutableStateOf(emptySet()) }
    val hiddenTop = with(LocalDensity.current) { HiddenTop.roundToPx() }
    val scroll = remember(list, seen, hiddenTop) { ColumnScroll(list, seen, hiddenTop) }
    SideEffect { scroll.update(ids) }
    LaunchedEffect(scroll) { scroll.watch() }
    return scroll
}

/** "1 commande plus urgente au-dessus", over the top of a scrolled column; a tap goes there. */
@Composable
internal fun AboveNotice(
    count: Int,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val c = PiliTheme.colors
    val d = PiliTheme.dimens
    val t = PiliTheme.typography
    Row(
        modifier =
            modifier
                .fillMaxWidth()
                .heightIn(min = NoticeHeight)
                .background(c.accentWarning, RoundedCornerShape(d.radiusMd))
                .clickable(role = Role.Button, onClick = onClick)
                .padding(horizontal = d.spaceMd),
        horizontalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(Icons.Filled.ArrowUpward, contentDescription = null, tint = c.textOnAccent, modifier = Modifier.size(NoticeIcon))
        Text(
            text = if (count == 1) vueText("webshop_above_one") else vueText("webshop_above_many", "count" to count),
            style = t.body.copy(fontSize = t.sizeLg, fontWeight = t.weightBold),
            color = c.textOnAccent,
        )
    }
}
