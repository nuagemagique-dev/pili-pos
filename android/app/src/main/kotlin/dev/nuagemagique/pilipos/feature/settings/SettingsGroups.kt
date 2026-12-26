package dev.nuagemagique.pilipos.feature.settings

import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme

private val MenuWidth = 240.dp
private val MenuItemHeight = 72.dp

/**
 * The five groups of the settings screen (left menu). A group a role would find empty is not offered; the panels keep
 * the access rules they had. Test tags `settings_group_<key>`.
 */
internal enum class SettingsGroup(
    val key: String,
    @StringRes val title: Int,
    val managerOnly: Boolean = false,
) {
    /** Employees, one tap switch, badges, language, training. */
    TEAM("team", R.string.ui_settings_group_team),

    /** Menu editor, product label, favourites, quick notes, gift vouchers, menu sync. */
    MENU("menu", R.string.ui_settings_group_menu),

    /** Table plan and service. */
    FLOOR("floor", R.string.ui_settings_group_floor, managerOnly = true),

    /** Till, FDM token, printers, beep. */
    DEVICES("devices", R.string.ui_settings_group_devices),

    /** Everything else: screens of other features, alerts, deliveries, online orders, Peppol. */
    ADVANCED("advanced", R.string.ui_settings_group_advanced),
}

/** The panels other view models draw, slotted into the layouts of [SettingsContent]; an empty slot draws nothing. */
@Suppress("LongParameterList") // One slot per panel another view model draws.
internal class SettingsSlots(
    val hubrise: @Composable () -> Unit = {},
    val peppol: @Composable () -> Unit = {},
    val alerts: @Composable () -> Unit = {},
    val menuSync: @Composable () -> Unit = {},
    val staffSwitch: @Composable () -> Unit = {},
    val vouchers: @Composable () -> Unit = {},
    val favourites: @Composable () -> Unit = {},
    val quickNotes: @Composable () -> Unit = {},
    val fdmToken: @Composable () -> Unit = {},
    val slipPrinters: @Composable () -> Unit = {},
    val service: @Composable () -> Unit = {},
    val lesson: @Composable () -> Unit = {},
    val forgottenShifts: @Composable () -> Unit = {},
)

/** The till's own width: the group menu on the left, then the panels of the group in two columns that scroll. */
@Composable
internal fun WideSettings(
    state: SettingsUiState,
    callbacks: SettingsCallbacks,
    slots: SettingsSlots,
    initialGroup: SettingsGroup,
) {
    var chosen by rememberSaveable { mutableStateOf(initialGroup) }
    val group = if (chosen.managerOnly && !state.isManager) SettingsGroup.TEAM else chosen
    val gap = PiliTheme.dimens.spaceLg
    Row(Modifier.fillMaxSize().padding(gap), horizontalArrangement = Arrangement.spacedBy(gap)) {
        GroupMenu(group, state.isManager) { chosen = it }
        // A new group starts at the top of its columns.
        key(group) {
            when (group) {
                SettingsGroup.TEAM -> TeamGroup(state, callbacks, slots)
                SettingsGroup.MENU -> MenuGroup(state, callbacks, slots)
                SettingsGroup.FLOOR -> FloorGroup(state, callbacks, slots)
                SettingsGroup.DEVICES -> DevicesGroup(state, callbacks, slots)
                SettingsGroup.ADVANCED -> AdvancedGroup(state, callbacks, slots)
            }
        }
    }
}

@Composable
private fun GroupMenu(
    current: SettingsGroup,
    manager: Boolean,
    onGroup: (SettingsGroup) -> Unit,
) {
    val c = PiliTheme.colors
    val t = PiliTheme.typography
    val shape = RoundedCornerShape(PiliTheme.dimens.radiusMd)
    Column(
        Modifier.width(MenuWidth).fillMaxHeight().verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm),
    ) {
        SettingsGroup.entries.filter { manager || !it.managerOnly }.forEach { group ->
            val active = group == current
            Box(
                Modifier
                    .fillMaxWidth()
                    .height(MenuItemHeight)
                    .background(if (active) c.selectedBg else c.bgSecondary, shape)
                    .clickable(role = Role.Tab) { onGroup(group) }
                    .semantics { selected = active }
                    .padding(horizontal = PiliTheme.dimens.spaceLg)
                    .testTag("settings_group_" + group.key),
                contentAlignment = Alignment.CenterStart,
            ) {
                Text(
                    uiText(group.title),
                    style = t.body.copy(fontSize = t.sizeLg, fontWeight = t.weightBold),
                    color = if (active) c.selectedFg else c.textPrimary,
                    maxLines = 1,
                )
            }
        }
    }
}

@Composable
private fun RowScope.GroupColumn(content: @Composable ColumnScope.() -> Unit) {
    Column(
        Modifier.weight(1f).fillMaxHeight().verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceLg),
        content = content,
    )
}

@Composable
private fun RowScope.TeamGroup(
    state: SettingsUiState,
    callbacks: SettingsCallbacks,
    slots: SettingsSlots,
) {
    if (state.isManager) {
        GroupColumn {
            EmployeesPanel(state, callbacks, Modifier, scrollList = false)
            slots.forgottenShifts()
        }
    }
    GroupColumn {
        TrainingPanel(state.training, state.trainingArmed, callbacks.onToggleTraining, callbacks.onCancelTraining)
        if (state.isManager) slots.lesson()
        LanguagePanel(state.language, callbacks.onLanguage)
        if (state.isManager) {
            slots.staffSwitch()
            BadgePanel(state.badge, callbacks.badge)
        }
    }
    if (!state.isManager) GroupColumn { }
}

@Composable
private fun RowScope.MenuGroup(
    state: SettingsUiState,
    callbacks: SettingsCallbacks,
    slots: SettingsSlots,
) {
    val rows = state.rows.filter { it.id == SettingsModule.MENU_SETTINGS_ID }
    GroupColumn {
        rows.forEach { row -> SettingsRowButton(row, callbacks.onRow) }
        ProductLabelPanel(state.productLabel, callbacks.onProductLabel)
        if (state.isManager) {
            slots.favourites()
            slots.menuSync()
        }
    }
    GroupColumn {
        if (state.isManager) {
            slots.quickNotes()
            slots.vouchers()
        }
    }
}

@Composable
private fun RowScope.FloorGroup(
    state: SettingsUiState,
    callbacks: SettingsCallbacks,
    slots: SettingsSlots,
) {
    GroupColumn { TablePlanPanel(state.tablePlan, state.takeawayFirst, callbacks) }
    GroupColumn { slots.service() }
}

@Composable
private fun RowScope.DevicesGroup(
    state: SettingsUiState,
    callbacks: SettingsCallbacks,
    slots: SettingsSlots,
) {
    GroupColumn {
        InfoPanel(state.info)
        if (state.isManager) slots.fdmToken()
    }
    GroupColumn {
        if (state.isManager) {
            state.kitchenPrinting?.let { KitchenPrintingPanel(it, callbacks.onKitchenPrinting) }
            slots.slipPrinters()
        }
        AddBeepPanel(state.addBeep, callbacks.onAddBeep)
    }
}

@Composable
private fun RowScope.AdvancedGroup(
    state: SettingsUiState,
    callbacks: SettingsCallbacks,
    slots: SettingsSlots,
) {
    GroupColumn {
        RowsPanel(state.rows.filter { it.id != SettingsModule.MENU_SETTINGS_ID }, callbacks.onRow, Modifier, scroll = false)
        if (state.isManager) slots.alerts()
        DeliveriesPanel(state.deliveries, state.deliveriesLoading, state.mailStatus, callbacks.onReloadDeliveries)
    }
    GroupColumn {
        IntegrationPanel(state.hubrise, callbacks.onToggleHubrise)
        if (state.hubrise.visible) slots.hubrise()
        slots.peppol()
    }
}
