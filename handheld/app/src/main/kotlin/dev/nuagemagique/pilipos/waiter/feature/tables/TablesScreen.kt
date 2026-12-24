package dev.nuagemagique.pilipos.waiter.feature.tables

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.core.TableCard
import dev.nuagemagique.pilipos.waiter.core.TablesView
import dev.nuagemagique.pilipos.waiter.core.Zone
import dev.nuagemagique.pilipos.waiter.data.PlanState
import dev.nuagemagique.pilipos.waiter.i18n.errorText
import dev.nuagemagique.pilipos.waiter.i18n.txt
import dev.nuagemagique.pilipos.waiter.ui.components.CenterState
import dev.nuagemagique.pilipos.waiter.ui.components.CenterText
import dev.nuagemagique.pilipos.waiter.ui.components.Lead
import dev.nuagemagique.pilipos.waiter.ui.components.Screen
import dev.nuagemagique.pilipos.waiter.ui.components.Shell
import dev.nuagemagique.pilipos.waiter.ui.components.SideButton
import dev.nuagemagique.pilipos.waiter.ui.components.Skeleton
import dev.nuagemagique.pilipos.waiter.ui.components.SmallButtonHeight
import dev.nuagemagique.pilipos.waiter.ui.components.WaiterHeader
import dev.nuagemagique.pilipos.waiter.ui.format.clockOf
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme

private const val COLUMNS = 3
private const val GREY_TILES = 12

/** More zones than this scroll sideways instead of sharing the width. */
private const val ZONES_SIDE_BY_SIDE = 3

/** The plan of the tables (T1 to T4). [zone] filters, null shows every zone. */
@Composable
fun TablesScreen(
    shell: Shell,
    plan: PlanState,
    zone: String?,
    onZone: (String?) -> Unit,
    onTable: (TableCard) -> Unit,
    onRetry: () -> Unit,
) {
    val view = plan.view
    Screen(
        shell = shell,
        header = {
            WaiterHeader(
                txt(R.string.hh_tables_title),
                lead = Lead.LOGO,
                light = shell.light,
                initial = shell.initial,
                onAccount = shell.onAccount,
            )
        },
        footer = if (view != null && view.zones.size >= 2) ({ ZoneBar(view.zones, zone, onZone) }) else null,
    ) {
        when {
            view != null && view.tables.isEmpty() -> CenterState { CenterText(txt(R.string.hh_tables_empty), quiet = true) }
            view != null -> Plan(view, zone, onTable)
            plan.error != null ->
                CenterState {
                    CenterText(txt(errorText(plan.error)))
                    SideButton(txt(R.string.hh_retry), onRetry, Modifier.fillMaxWidth())
                }
            else -> GreyPlan()
        }
    }
}

@Composable
private fun Plan(
    view: TablesView,
    zone: String?,
    onTable: (TableCard) -> Unit,
) {
    val zones = view.zones.filter { zone == null || it.letter == zone }
    // A table outside every zone is never hidden.
    val loose = view.tables.filter { card -> view.zones.none { it.letter == card.zone } }
    LazyVerticalGrid(
        columns = GridCells.Fixed(COLUMNS),
        modifier = Modifier.fillMaxSize().testTag("plan"),
        contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        view.staleSince?.let { since ->
            item(span = { GridItemSpan(maxLineSpan) }) { Caption(txt(R.string.hh_tables_stale, clockOf(since))) }
        }
        zones.forEach { shown ->
            item(key = "zone-${shown.letter}", span = { GridItemSpan(maxLineSpan) }) { Caption(zoneName(shown)) }
            items(view.tables.filter { it.zone == shown.letter }, key = { it.number }) { TableTile(it, { onTable(it) }) }
        }
        if (zone == null && loose.isNotEmpty()) {
            if (zones.isEmpty()) item(span = { GridItemSpan(maxLineSpan) }) { Box(Modifier.height(8.dp)) }
            items(loose, key = { it.number }) { TableTile(it, { onTable(it) }) }
        }
    }
}

@Composable
private fun Caption(text: String) {
    val type = PiliTheme.typography
    Text(
        text,
        modifier = Modifier.padding(top = 12.dp),
        style = type.body.copy(fontSize = 14.sp, lineHeight = 19.sp, fontWeight = type.weightBold),
        color = PiliTheme.colors.textSecondary,
    )
}

@Composable
private fun zoneName(zone: Zone): String = zone.name?.let { txt(R.string.hh_tables_zone, zone.letter, it) } ?: zone.letter

@Composable
private fun GreyPlan() {
    Column(
        Modifier.padding(start = 16.dp, end = 16.dp, top = 44.dp).testTag("plan_loading"),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        repeat(GREY_TILES / COLUMNS) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                repeat(COLUMNS) { Skeleton(TileHeight, Modifier.weight(1f)) }
            }
        }
    }
}

@Composable
private fun ZoneBar(
    zones: List<Zone>,
    chosen: String?,
    onZone: (String?) -> Unit,
) {
    val sideBySide = zones.size <= ZONES_SIDE_BY_SIDE
    val row = Modifier.fillMaxWidth()
    Row(
        if (sideBySide) row else row.horizontalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        val each = if (sideBySide) Modifier.weight(1f) else Modifier.widthIn(min = 96.dp)
        ZoneButton(txt(R.string.hh_tables_all), chosen == null, { onZone(null) }, each.testTag("zone_all"))
        zones.forEach { zone ->
            ZoneButton(zoneName(zone), chosen == zone.letter, { onZone(zone.letter) }, each.testTag("zone_${zone.letter}"))
        }
    }
}

@Composable
private fun ZoneButton(
    text: String,
    chosen: Boolean,
    onClick: () -> Unit,
    modifier: Modifier,
) {
    val colors = PiliTheme.colors
    val type = PiliTheme.typography
    Box(
        modifier
            .height(SmallButtonHeight)
            .background(if (chosen) colors.selectedBg else colors.bgSurface, RoundedCornerShape(PiliTheme.dimens.radiusMd))
            .clickable(role = Role.Tab, onClick = onClick)
            .semantics { selected = chosen }
            .padding(horizontal = 8.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text,
            style = type.label,
            color = if (chosen) colors.selectedFg else colors.textPrimary,
            maxLines = 1,
            softWrap = false,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
