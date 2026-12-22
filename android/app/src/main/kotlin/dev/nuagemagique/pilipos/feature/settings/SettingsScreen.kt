@file:Suppress("TooManyFunctions")

package dev.nuagemagique.pilipos.feature.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.viewmodel.compose.viewModel
import dagger.Lazy
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.feature.settings.alerts.NumberEntryActions
import dev.nuagemagique.pilipos.feature.settings.alerts.NumberEntryDialog
import dev.nuagemagique.pilipos.feature.settings.alerts.OwnerAlertsCallbacks
import dev.nuagemagique.pilipos.feature.settings.alerts.OwnerAlertsSection
import dev.nuagemagique.pilipos.feature.settings.alerts.OwnerAlertsViewModel
import dev.nuagemagique.pilipos.feature.settings.favourites.FavouritesCallbacks
import dev.nuagemagique.pilipos.feature.settings.favourites.FavouritesSection
import dev.nuagemagique.pilipos.feature.settings.favourites.FavouritesUiState
import dev.nuagemagique.pilipos.feature.settings.favourites.FavouritesViewModel
import dev.nuagemagique.pilipos.feature.settings.fdmtoken.FdmTokenCallbacks
import dev.nuagemagique.pilipos.feature.settings.fdmtoken.FdmTokenSection
import dev.nuagemagique.pilipos.feature.settings.fdmtoken.FdmTokenUiState
import dev.nuagemagique.pilipos.feature.settings.fdmtoken.FdmTokenViewModel
import dev.nuagemagique.pilipos.feature.settings.menusync.MenuSyncCallbacks
import dev.nuagemagique.pilipos.feature.settings.menusync.MenuSyncSection
import dev.nuagemagique.pilipos.feature.settings.menusync.MenuSyncViewModel
import dev.nuagemagique.pilipos.feature.settings.quicknotes.QuickNotesCallbacks
import dev.nuagemagique.pilipos.feature.settings.quicknotes.QuickNotesSection
import dev.nuagemagique.pilipos.feature.settings.quicknotes.QuickNotesUiState
import dev.nuagemagique.pilipos.feature.settings.quicknotes.QuickNotesViewModel
import dev.nuagemagique.pilipos.feature.settings.slipprinters.SlipPrintersCallbacks
import dev.nuagemagique.pilipos.feature.settings.slipprinters.SlipPrintersSection
import dev.nuagemagique.pilipos.feature.settings.slipprinters.SlipPrintersUiState
import dev.nuagemagique.pilipos.feature.settings.slipprinters.SlipPrintersViewModel
import dev.nuagemagique.pilipos.feature.settings.staffswitch.StaffSwitchSection
import dev.nuagemagique.pilipos.feature.settings.staffswitch.StaffSwitchViewModel
import dev.nuagemagique.pilipos.feature.settings.vouchers.GiftVoucherCallbacks
import dev.nuagemagique.pilipos.feature.settings.vouchers.GiftVoucherSection
import dev.nuagemagique.pilipos.feature.settings.vouchers.GiftVoucherUiState
import dev.nuagemagique.pilipos.feature.settings.vouchers.GiftVoucherViewModel
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.nav.AppNavigator
import dev.nuagemagique.pilipos.nav.NavRegistry
import dev.nuagemagique.pilipos.nav.SettingsEntry
import dev.nuagemagique.pilipos.ui.components.ConfirmDialog
import dev.nuagemagique.pilipos.ui.components.KeypadKind
import dev.nuagemagique.pilipos.ui.components.KeypadSymbols
import dev.nuagemagique.pilipos.ui.components.PiliButton
import dev.nuagemagique.pilipos.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.ui.components.PiliDialog
import dev.nuagemagique.pilipos.ui.components.PinDialog
import dev.nuagemagique.pilipos.ui.components.PinMode
import dev.nuagemagique.pilipos.ui.components.PinPadTexts
import dev.nuagemagique.pilipos.ui.di.rememberEntryPoint
import dev.nuagemagique.pilipos.ui.format.PosDateTime
import dev.nuagemagique.pilipos.ui.scaffold.HeaderArea
import dev.nuagemagique.pilipos.ui.scaffold.PosScaffold
import dev.nuagemagique.pilipos.ui.state.LanguageChoices
import dev.nuagemagique.pilipos.ui.state.ProductLabel
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.DeliveryView
import uniffi.pos_ffi.MailStatus
import uniffi.pos_ffi.PosSettings
import uniffi.pos_ffi.SwitchChange
import uniffi.pos_ffi.User

/** Width from which the three columns of `SettingsView.vue` are drawn; narrower, the panels stack in one column. */
private val WideLayoutMin = 900.dp

/** Tallest the ticket deliveries panel grows in the third column before its list scrolls. */
private val DeliveriesMaxHeight = 420.dp

/** Height of a row of the settings rows section. */
private val RowHeight = 64.dp

/** The latest HubRise switch changes shown (`log.slice(0, 5)`). */
private const val LOG_SHOWN = 5

/** Everything the operator can do on the settings screen, except the HubRise panel ([HubriseCallbacks]). */
internal data class SettingsCallbacks(
    val onToggleTraining: () -> Unit = {},
    val onCancelTraining: () -> Unit = {},
    val onKitchenPrinting: (Boolean) -> Unit = {},
    val onLanguage: (AppLanguage) -> Unit = {},
    val onProductLabel: (ProductLabel) -> Unit = {},
    val onAddBeep: (Boolean) -> Unit = {},
    val onTablePlanInput: (String) -> Unit = {},
    val onZoneNamesInput: (String) -> Unit = {},
    val onSaveTablePlan: () -> Unit = {},
    val takeawayFirst: TakeawayFirstActions = TakeawayFirstActions(),
    val onRow: (SettingsEntry) -> Unit = {},
    val onNewName: (String) -> Unit = {},
    val onNewInsz: (String) -> Unit = {},
    val onNewRole: (NewRole) -> Unit = {},
    val onAddEmployee: () -> Unit = {},
    val onPin: (User) -> Unit = {},
    val onDeactivate: (String) -> Unit = {},
    val onPresence: (User) -> Unit = {},
    val onToggleHubrise: () -> Unit = {},
    val onReloadDeliveries: () -> Unit = {},
    val badge: BadgeCallbacks = BadgeCallbacks(),
)

/** What the PIN dialogs of the screen call (the view model's PIN flow). */
internal data class SettingsPinActions(
    val onChosen: suspend (String) -> Unit = {},
    val onManagerPin: suspend (String) -> Unit = {},
    val describeError: (Throwable) -> String = { it.message.orEmpty() },
    val onDone: () -> Unit = {},
    val onCancel: () -> Unit = {},
    /** The manager's PIN that turns training mode on (the engine checks it and may refuse). */
    val onTrainingPin: suspend (String) -> Unit = {},
    /** The training PIN dialog finished or was cancelled. */
    val onTrainingPinClose: () -> Unit = {},
)

/** What the confirmation dialog of a deactivation calls. */
internal data class DeactivateActions(
    val onConfirm: (String) -> Unit = {},
    val onCancel: () -> Unit = {},
)

/**
 * The settings route (`SettingsView.vue`): builds [SettingsViewModel] and [HubriseViewModel] from the application
 * graph and draws [SettingsContent] in the staff scaffold. The rows are the settings rows of [registry] the role
 * may see; a tap opens `row.route` through [navigator] and nothing else (UI-PD308). The screen renders with the
 * engine closed, never navigates when it starts and asks the mail status once on open. The root carries the tag
 * `placeholder_settings` (PD204).
 */
@Suppress("LongMethod")
@Composable
internal fun SettingsRoute(
    navigator: AppNavigator,
    registry: Lazy<NavRegistry>,
    entry: SettingsFeatureEntryPoint = rememberEntryPoint<SettingsFeatureEntryPoint>(),
) {
    val model = viewModel { SettingsViewModel(entry) }
    val hubriseModel = viewModel { HubriseViewModel(entry) }
    val peppolModel = viewModel { PeppolViewModel(entry) }
    val alertsModel = viewModel { OwnerAlertsViewModel(entry) }
    val menuSyncModel = viewModel { MenuSyncViewModel(entry) }
    val vouchersModel = viewModel { GiftVoucherViewModel(entry) }
    val quickNotesModel = viewModel { QuickNotesViewModel(entry) }
    val slipPrintersModel = viewModel { SlipPrintersViewModel(entry) }
    val favouritesModel = viewModel { FavouritesViewModel(entry) }
    val fdmTokenModel = viewModel { FdmTokenViewModel(entry) }
    val staffSwitchModel = viewModel { StaffSwitchViewModel(entry) }
    val loaded by model.state.collectAsState()
    val hubrise by hubriseModel.state.collectAsState()
    val peppol by peppolModel.state.collectAsState()
    val alerts by alertsModel.state.collectAsState()
    val menuSync by menuSyncModel.state.collectAsState()
    val vouchers by vouchersModel.state.collectAsState()
    val quickNotes by quickNotesModel.state.collectAsState()
    val slipPrinters by slipPrintersModel.state.collectAsState()
    val favourites by favouritesModel.state.collectAsState()
    val fdmToken by fdmTokenModel.state.collectAsState()
    val staffSwitch by staffSwitchModel.state.collectAsState()
    val pending by entry.webshop().pendingCount.collectAsState()
    LaunchedEffect(hubriseModel) {
        hubriseModel.effects.collect {
            when (it) {
                is HubriseEffect.ChannelSaved, is HubriseEffect.Pulled -> entry.webshop().fetchOrders()
            }
        }
    }
    val rows = remember(loaded.isManager) { visibleRows(registry.get().settingsEntries, loaded.isManager) }
    val state = loaded.copy(rows = rows)
    val callbacks = settingsCallbacks(model, navigator)
    val pinActions = pinActionsOf(model)
    val hubriseCallbacks = hubriseCallbacksOf(hubriseModel)
    val badgeActions = badgeActionsOf(model.badge)
    val alertsCallbacks = alertsCallbacksOf(alertsModel)
    val vouchersCallbacks = vouchersCallbacksOf(vouchersModel)
    val quickNotesCallbacks = quickNotesCallbacksOf(quickNotesModel)
    val slipPrintersCallbacks = slipPrintersCallbacksOf(slipPrintersModel)
    val favouritesCallbacks = FavouritesCallbacks(onMode = favouritesModel::setMode, onRemove = favouritesModel::remove)
    val fdmTokenCallbacks = FdmTokenCallbacks(fdmTokenModel::enter, fdmTokenModel::confirm, fdmTokenModel::cancel)
    LaunchedEffect(model) { entry.delivery().refreshMailStatus() }
    // The menu sync status is read every 30 s while its panel is shown, and no longer once it is left.
    DisposableEffect(menuSyncModel, menuSync.shown) {
        if (menuSync.shown) menuSyncModel.startPolling()
        onDispose { menuSyncModel.stopPolling() }
    }
    // The panel is read every 30 s while the screen is shown, and no longer once it is left.
    DisposableEffect(peppolModel, peppol.isManager) {
        if (peppol.isManager) peppolModel.startPolling()
        onDispose { peppolModel.stopPolling() }
    }
    PosScaffold(
        HeaderArea.SETTINGS,
        navigator,
        modifier = Modifier.testTag("placeholder_settings"),
        overlay = {
            SettingsDialogs(
                state = state,
                pinActions = pinActions,
                deactivate = DeactivateActions(onConfirm = model::deactivate, onCancel = model::cancelDeactivate),
                badge = badgeActions,
                takeawayFirst = callbacks.takeawayFirst,
            )
            alerts.entry?.let { number ->
                NumberEntryDialog(number, alertsActionsOf(alertsModel))
            }
        },
    ) {
        SettingsContent(
            state,
            callbacks,
            hubriseSection = { HubriseSection(hubrise, pending, hubriseCallbacks) },
            peppolSection = { PeppolSection(peppol, PeppolCallbacks(onRetry = peppolModel::retry)) },
            alertsSection = { OwnerAlertsSection(alerts, alertsCallbacks) },
            menuSyncSection = {
                if (menuSync.shown) MenuSyncSection(menuSync, MenuSyncCallbacks(menuSyncModel::syncNow, menuSyncModel::retry))
            },
            managerPanels = {
                ManagerPanels(
                    vouchers,
                    vouchersCallbacks,
                    quickNotes,
                    quickNotesCallbacks,
                    favourites,
                    favouritesCallbacks,
                    fdmToken,
                    fdmTokenCallbacks,
                    slipPrinters,
                    slipPrintersCallbacks,
                    staffSwitch = { StaffSwitchSection(staffSwitch, staffSwitchModel::setEnabled) },
                )
            },
        )
    }
}

private fun vouchersCallbacksOf(model: GiftVoucherViewModel) =
    GiftVoucherCallbacks(model::toggleEnabled, model::setValidity, model::setMax, model::save)

private fun quickNotesCallbacksOf(model: QuickNotesViewModel) =
    QuickNotesCallbacks(
        onUp = model::up,
        onDown = model::down,
        onRemove = model::remove,
        onAdd = model::startAdd,
        onAddConfirm = model::add,
        onAddCancel = model::cancelAdd,
        onSave = model::save,
    )

private fun slipPrintersCallbacksOf(model: SlipPrintersViewModel) =
    SlipPrintersCallbacks(
        onAdd = model::startAdd,
        onEditName = model::editName,
        onEditAddress = model::editAddress,
        onPaper = model::togglePaper,
        onLanguage = model::nextLanguage,
        onRemove = model::remove,
        onEntryConfirm = model::confirmEntry,
        onEntryCancel = model::cancelEntry,
        onToggleCategory = model::toggleCategory,
        onCategory = model::setCategory,
        onProduct = model::setProduct,
        onSave = model::save,
    )

/** The manager panels of the second column: staff switch, gift vouchers, favourites, quick notes, FDM token and slip printers. */
@Composable
internal fun ManagerPanels(
    vouchers: GiftVoucherUiState,
    vouchersCallbacks: GiftVoucherCallbacks,
    quickNotes: QuickNotesUiState = QuickNotesUiState(),
    quickNotesCallbacks: QuickNotesCallbacks = QuickNotesCallbacks(),
    favourites: FavouritesUiState = FavouritesUiState(),
    favouritesCallbacks: FavouritesCallbacks = FavouritesCallbacks(),
    fdmToken: FdmTokenUiState = FdmTokenUiState(),
    fdmTokenCallbacks: FdmTokenCallbacks = FdmTokenCallbacks(),
    slipPrinters: SlipPrintersUiState = SlipPrintersUiState(),
    slipPrintersCallbacks: SlipPrintersCallbacks = SlipPrintersCallbacks(),
    staffSwitch: @Composable () -> Unit = {},
) {
    Column(verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceMd)) {
        staffSwitch()
        GiftVoucherSection(vouchers, vouchersCallbacks)
        FavouritesSection(favourites, favouritesCallbacks)
        QuickNotesSection(quickNotes, quickNotesCallbacks)
        FdmTokenSection(fdmToken, fdmTokenCallbacks)
        SlipPrintersSection(slipPrinters, slipPrintersCallbacks)
    }
}

/** What the screen calls on [model]; a row tap opens `row.route` on [navigator] (UI-PD308). */
private fun settingsCallbacks(
    model: SettingsViewModel,
    navigator: AppNavigator,
): SettingsCallbacks =
    SettingsCallbacks(
        onToggleTraining = model::toggleTraining,
        onCancelTraining = model::cancelTraining,
        onKitchenPrinting = model::setKitchenPrinting,
        onLanguage = model::setLanguage,
        onProductLabel = model::setProductLabel,
        onAddBeep = model::setAddBeep,
        onTablePlanInput = model::setTablePlanInput,
        onZoneNamesInput = model::setZoneNamesInput,
        onSaveTablePlan = model::saveTablePlan,
        takeawayFirst =
            TakeawayFirstActions(
                onEdit = model::openTakeawayFirst,
                onKey = model::pressTakeawayFirst,
                onConfirm = model::confirmTakeawayFirst,
                onCancel = model::cancelTakeawayFirst,
            ),
        onRow = { navigator.navigate(it.route) },
        onNewName = model::setNewName,
        onNewInsz = model::setNewInsz,
        onNewRole = model::setNewRole,
        onAddEmployee = model::addEmployee,
        onPin = model::openPin,
        onDeactivate = model::deactivate,
        onPresence = model::togglePresence,
        onToggleHubrise = model::toggleHubrise,
        onReloadDeliveries = model::reloadDeliveries,
        badge = badgeCallbacksOf(model.badge),
    )

/** What the badge panel and the employee rows call on [model]. */
private fun badgeCallbacksOf(model: SettingsBadgeModel): BadgeCallbacks =
    BadgeCallbacks(
        onToggle = model::toggle,
        onReader = model::setReader,
        onToggleLogin = model::toggleLogin,
        onEditField = model::editField,
        onKey = model::onKey,
        onSaveTiming = model::saveTiming,
        onEmployee = model::onEmployee,
    )

/** What the badge dialogs call on [model]. */
private fun badgeActionsOf(model: SettingsBadgeModel): BadgeDialogActions =
    BadgeDialogActions(
        onCancelEnrol = model::cancelEnrol,
        onEnrolPin = model::confirmEnrolPin,
        onEnrolDone = model::onEnrolDone,
        describeError = model::describe,
        onConfirmRevoke = model::confirmRevoke,
        onCancelRevoke = model::cancelRevoke,
    )

/** The PIN flow of [model] as the PIN dialogs call it. */
private fun pinActionsOf(model: SettingsViewModel): SettingsPinActions =
    SettingsPinActions(
        onChosen = model::submitChosenPin,
        onManagerPin = model::confirmWithManagerPin,
        describeError = model::describe,
        onDone = model::onPinDone,
        onCancel = model::closePin,
        onTrainingPin = model::enableTraining,
        onTrainingPinClose = model::closeTrainingPin,
    )

/** What the owner alerts panel calls on [model]. */
private fun alertsCallbacksOf(model: OwnerAlertsViewModel): OwnerAlertsCallbacks =
    OwnerAlertsCallbacks(
        onToggleEnabled = model::toggleEnabled,
        onToggleKind = model::toggleKind,
        onLanguage = model::setLanguage,
        onLabel = model::setLabel,
        onEdit = model::openEntry,
        onSave = model::save,
        onTest = model::sendTest,
    )

/** What the number dialog of the owner alerts panel calls on [model]. */
private fun alertsActionsOf(model: OwnerAlertsViewModel): NumberEntryActions =
    NumberEntryActions(
        onKey = model::pressKey,
        onMinus = model::toggleMinus,
        onConfirm = model::confirmEntry,
        onCancel = model::cancelEntry,
    )

/** What the online orders panel calls on [model]. */
private fun hubriseCallbacksOf(model: HubriseViewModel): HubriseCallbacks =
    HubriseCallbacks(
        onPull = model::pullNow,
        onChannelKind = model::setChannelKind,
        onChannelCharge = model::setChannelChargePolicy,
        onNewChannel = model::setNewChannel,
        onAddChannel = model::addChannel,
    )

/**
 * The settings screen, stateless: three columns for 1920 x 1080 dp (training, language, product label and the
 * rows of other features; the employees of a manager; the information, the HubRise switch, the ticket deliveries
 * and the HubRise panel), or one scrolling column on a narrow window. Test tags: `settings_content`,
 * `settings_training`, `settings_language`, `settings_labels`, `settings_rows`, `settings_row_<id>`,
 * `settings_workers`, `settings_info`, `integration_switch`, `settings_deliveries`.
 */
@Composable
internal fun SettingsContent(
    state: SettingsUiState,
    callbacks: SettingsCallbacks,
    modifier: Modifier = Modifier,
    hubriseSection: @Composable () -> Unit = {},
    peppolSection: @Composable () -> Unit = {},
    alertsSection: @Composable () -> Unit = {},
    managerPanels: (@Composable () -> Unit)? = null,
    menuSyncSection: @Composable () -> Unit = {},
) {
    BoxWithConstraints(modifier.fillMaxSize().background(PiliTheme.colors.bgPrimary).testTag("settings_content")) {
        if (maxWidth >= WideLayoutMin) {
            WideLayout(state, callbacks, ManagerSlots(hubriseSection, peppolSection, alertsSection, managerPanels, menuSyncSection))
        } else {
            NarrowLayout(state, callbacks, ManagerSlots(hubriseSection, peppolSection, alertsSection, managerPanels, menuSyncSection))
        }
    }
}

@Composable
private fun WideLayout(
    state: SettingsUiState,
    callbacks: SettingsCallbacks,
    slots: ManagerSlots,
) {
    val gap = PiliTheme.dimens.spaceLg
    Row(Modifier.fillMaxSize().padding(gap), horizontalArrangement = Arrangement.spacedBy(gap)) {
        // Each column scrolls as a whole (D3 PRO review 2026-12-18: with the larger text a fixed share left the
        // employee list a few pixels high).
        Column(
            Modifier.weight(1f).fillMaxHeight().verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(gap),
        ) {
            TrainingPanel(state.training, state.trainingArmed, callbacks.onToggleTraining, callbacks.onCancelTraining)
            LanguagePanel(state.language, callbacks.onLanguage)
            ProductLabelPanel(state.productLabel, callbacks.onProductLabel)
            AddBeepPanel(state.addBeep, callbacks.onAddBeep)
            if (state.isManager) state.kitchenPrinting?.let { KitchenPrintingPanel(it, callbacks.onKitchenPrinting) }
            RowsPanel(state.rows, callbacks.onRow, Modifier, scroll = false)
        }
        if (state.isManager) {
            Column(
                Modifier.weight(1f).fillMaxHeight().verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(gap),
            ) {
                EmployeesPanel(state, callbacks, Modifier, scrollList = false)
                slots.managerPanels?.let { ManagerPanelsSlot(it) }
            }
        }
        Column(
            Modifier.weight(1f).fillMaxHeight().verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(gap),
        ) {
            if (state.isManager) TablePlanPanel(state.tablePlan, state.takeawayFirst, callbacks)
            if (state.isManager) BadgePanel(state.badge, callbacks.badge)
            if (state.isManager) slots.menuSync()
            if (state.isManager) slots.alerts()
            InfoPanel(state.info)
            IntegrationPanel(state.hubrise, callbacks.onToggleHubrise)
            if (state.hubrise.visible) slots.hubrise()
            slots.peppol()
            DeliveriesPanel(state.deliveries, state.deliveriesLoading, state.mailStatus, callbacks.onReloadDeliveries)
        }
    }
}

@Composable
private fun NarrowLayout(
    state: SettingsUiState,
    callbacks: SettingsCallbacks,
    slots: ManagerSlots,
) {
    val gap = PiliTheme.dimens.spaceMd
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(gap),
        verticalArrangement = Arrangement.spacedBy(gap),
    ) {
        RowsPanel(state.rows, callbacks.onRow, Modifier, scroll = false)
        TrainingPanel(state.training, state.trainingArmed, callbacks.onToggleTraining, callbacks.onCancelTraining)
        LanguagePanel(state.language, callbacks.onLanguage)
        ProductLabelPanel(state.productLabel, callbacks.onProductLabel)
        AddBeepPanel(state.addBeep, callbacks.onAddBeep)
        if (state.isManager) state.kitchenPrinting?.let { KitchenPrintingPanel(it, callbacks.onKitchenPrinting) }
        if (state.isManager) TablePlanPanel(state.tablePlan, state.takeawayFirst, callbacks)
        if (state.isManager) BadgePanel(state.badge, callbacks.badge)
        if (state.isManager) slots.menuSync()
        if (state.isManager) slots.alerts()
        if (state.isManager) EmployeesPanel(state, callbacks, Modifier, scrollList = false)
        if (state.isManager) slots.managerPanels?.invoke()
        InfoPanel(state.info)
        IntegrationPanel(state.hubrise, callbacks.onToggleHubrise)
        if (state.hubrise.visible) slots.hubrise()
        slots.peppol()
        DeliveriesPanel(state.deliveries, state.deliveriesLoading, state.mailStatus, callbacks.onReloadDeliveries)
    }
}

/** The panels other view models draw, slotted into the layouts of [SettingsContent]. */
private class ManagerSlots(
    val hubrise: @Composable () -> Unit,
    val peppol: @Composable () -> Unit,
    val alerts: @Composable () -> Unit,
    val managerPanels: (@Composable () -> Unit)?,
    val menuSync: @Composable () -> Unit,
)

/** The manager panels under the employees: at most half of the column, scrolling inside when it needs more. */
@Composable
private fun ManagerPanelsSlot(managerPanels: @Composable () -> Unit) {
    Column(Modifier.fillMaxWidth().heightIn(max = ManagerPanelsMaxHeight).verticalScroll(rememberScrollState())) { managerPanels() }
}

private val ManagerPanelsMaxHeight = 480.dp

// ── Column 1: training, language, product label, rows ─────────────

@Composable
private fun TrainingPanel(
    training: Boolean,
    armed: Boolean,
    onToggle: () -> Unit,
    onCancel: () -> Unit,
) {
    Panel(
        modifier = Modifier.testTag("settings_training"),
        borderColor = if (training) PiliTheme.colors.accentTraining else PiliTheme.colors.border,
    ) {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
            PanelTitle(vueText("training_mode"), Modifier.weight(1f))
            TrainingToggle(
                on = training,
                text = if (training) vueText("settings_training_on") else vueText("settings_training_off"),
                onClick = onToggle,
                modifier = Modifier.testTag("settings_training_toggle"),
            )
        }
        PanelText(vueText("settings_training_effect"))
    }
    // A real question, with no time limit, in the violet of training (UX review 2026-12-18 sections 8.1 and 8.2).
    if (armed) {
        ConfirmDialog(
            title = if (training) vueText("settings_training_confirm_off") else vueText("settings_training_confirm_on"),
            message =
                if (training) uiText(R.string.ui_settings_training_off_message) else vueText("settings_training_pin_hint"),
            confirmText =
                if (training) uiText(R.string.ui_settings_training_off_action) else uiText(R.string.ui_settings_training_on_action),
            cancelText = vueText("back"),
            onConfirm = onToggle,
            onCancel = onCancel,
            training = true,
            modifier = Modifier.testTag("settings_training_dialog"),
        )
    }
}

@Composable
private fun LanguagePanel(
    language: AppLanguage,
    onLanguage: (AppLanguage) -> Unit,
) {
    Panel(modifier = Modifier.testTag("settings_language")) {
        PanelTitle(vueText("language"))
        SegmentedControl(
            options = LanguageChoices.map { Triple(it, it.code, vueText("settings_lang_name_" + it.code)) },
            selected = language,
            onSelect = onLanguage,
            tag = "settings_lang",
        )
        PanelText(vueText("settings_language_note"))
    }
}

@Composable
private fun ProductLabelPanel(
    label: ProductLabel,
    onLabel: (ProductLabel) -> Unit,
) {
    Panel(modifier = Modifier.testTag("settings_labels")) {
        PanelTitle(vueText("settings_product_label"))
        SegmentedControl(
            options = ProductLabel.entries.map { Triple(it, it.code, vueText("settings_product_label_" + it.code)) },
            selected = label,
            onSelect = onLabel,
            tag = "settings_label",
        )
        PanelText(vueText("settings_product_label_note"))
    }
}

private val BeepSwitchWidth = 240.dp

/** The beep on each add (`settings_add_beep`): this terminal only, on until switched off. */
@Composable
private fun AddBeepPanel(
    on: Boolean,
    onChange: (Boolean) -> Unit,
) {
    Panel(modifier = Modifier.testTag("settings_beep")) {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
            PanelTitle(vueText("settings_add_beep"), Modifier.weight(1f))
            SegmentedControl(
                options =
                    listOf(
                        Triple(true, "on", vueText("settings_add_beep_on")),
                        Triple(false, "off", vueText("settings_add_beep_off")),
                    ),
                selected = on,
                onSelect = onChange,
                tag = "settings_beep",
                modifier = Modifier.width(BeepSwitchWidth),
            )
        }
        PanelText(vueText("settings_add_beep_note"))
    }
}

/** The kitchen printing switch of a manager: bar and kitchen slips printed or not. Test tag `settings_kitchen`. */
@Composable
private fun KitchenPrintingPanel(
    on: Boolean,
    onChange: (Boolean) -> Unit,
) {
    Panel(modifier = Modifier.testTag("settings_kitchen")) {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
            PanelTitle(uiText(R.string.ui_settings_kitchen_title), Modifier.weight(1f))
            SegmentedControl(
                options =
                    listOf(
                        Triple(true, "on", vueText("settings_add_beep_on")),
                        Triple(false, "off", vueText("settings_add_beep_off")),
                    ),
                selected = on,
                onSelect = onChange,
                tag = "settings_kitchen",
                modifier = Modifier.width(BeepSwitchWidth),
            )
        }
        PanelText(uiText(R.string.ui_settings_kitchen_note))
    }
}

/** The table plan of a manager: the plan in use, a field and its save button (`.table-plan`). */
@Composable
private fun TablePlanPanel(
    plan: TablePlanState,
    takeawayFirst: Int?,
    callbacks: SettingsCallbacks,
) {
    Panel(modifier = Modifier.testTag("settings_tables")) {
        PanelTitle(vueText("settings_tables"))
        if (plan.plan != null) {
            Text(
                vueText("settings_tables_current", "count" to plan.count, "plan" to plan.plan),
                style = PiliTheme.typography.body,
                color = PiliTheme.colors.textPrimary,
                modifier = Modifier.testTag("settings_tables_current"),
            )
        }
        Row(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            SettingsTextField(
                value = plan.input,
                onValueChange = callbacks.onTablePlanInput,
                placeholder = vueText("settings_tables_placeholder"),
                modifier = Modifier.weight(1f).testTag("settings_tables_input"),
                mono = true,
                title = vueText("settings_tables"),
                kind = KeypadKind.Text(maxLen = TABLE_PLAN_MAX, symbols = KeypadSymbols.TablePlan, space = true, caseToggle = true),
            )
            // The optional names of the zones (UX audit T1): "A · Salle, B · Terrasse".
            SettingsTextField(
                value = plan.zoneNamesInput,
                onValueChange = callbacks.onZoneNamesInput,
                placeholder = vueText("settings_zone_names_placeholder"),
                modifier = Modifier.weight(1f).testTag("settings_zone_names_input"),
                mono = true,
                title = vueText("settings_zone_names"),
                kind = KeypadKind.Text(maxLen = ZONE_NAMES_MAX, symbols = KeypadSymbols.ZoneNames, space = true, caseToggle = true),
            )
            ActionButton(vueText("settings_tables_save"), callbacks.onSaveTablePlan, Modifier.testTag("settings_tables_save"))
        }
        if (plan.error != null) {
            Text(
                plan.error,
                style = PiliTheme.typography.body,
                color = PiliTheme.colors.accentDanger,
                modifier = Modifier.testTag("settings_tables_error"),
            )
        }
        PanelText(vueText("settings_tables_note"))
        TakeawayFirstRow(takeawayFirst, callbacks.takeawayFirst.onEdit)
    }
}

/**
 * The rows the other features contribute (UI-PD308): one button per row, in the order given, tagged
 * `settings_row_<id>`. Nothing here knows what a route is: a tap hands the row to [onRow].
 */
@Composable
private fun RowsPanel(
    rows: List<SettingsEntry>,
    onRow: (SettingsEntry) -> Unit,
    modifier: Modifier,
    scroll: Boolean,
) {
    Panel(modifier = modifier.testTag("settings_rows"), scroll = scroll) {
        PanelTitle(uiText(R.string.ui_settings_rows_title))
        rows.forEach { row -> SettingsRowButton(row, onRow) }
    }
}

@Composable
private fun SettingsRowButton(
    row: SettingsEntry,
    onRow: (SettingsEntry) -> Unit,
) {
    val colors = PiliTheme.colors
    Box(
        Modifier
            .fillMaxWidth()
            .heightIn(min = RowHeight)
            .background(colors.bgSurface, RoundedCornerShape(PiliTheme.dimens.radiusMd))
            .clickable { onRow(row) }
            .padding(horizontal = PiliTheme.dimens.spaceMd)
            .testTag("settings_row_" + row.id),
        contentAlignment = Alignment.CenterStart,
    ) {
        Text(
            uiText(row.titleRes),
            style = PiliTheme.typography.body.copy(fontWeight = PiliTheme.typography.weightBold),
            color = colors.textPrimary,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

// ── Column 2: employees ───────────────────────────────────────────

@Composable
private fun EmployeesPanel(
    state: SettingsUiState,
    callbacks: SettingsCallbacks,
    modifier: Modifier,
    scrollList: Boolean,
) {
    Panel(modifier = modifier.testTag("settings_workers")) {
        PanelTitle(vueText("employees"))
        PanelText(vueText("settings_presence_note"), Modifier.testTag("settings_presence_note"))
        val block = state.presenceBlock
        if (state.isManager && block != null) {
            PanelText(
                vueText(if (block == PresenceBlock.Training) "err_presence_training" else "settings_presence_fdm_down"),
                Modifier.testTag("settings_presence_block"),
                color = PiliTheme.colors.accentWarning,
            )
        }
        val listModifier = if (scrollList) Modifier.weight(1f).verticalScroll(rememberScrollState()) else Modifier
        Column(listModifier.fillMaxWidth()) {
            state.users.forEach { user -> WorkerRow(user, state, callbacks) }
        }
        AddEmployeeForm(state.form, callbacks)
    }
}

@Suppress("LongMethod")
@Composable
private fun WorkerRow(
    user: User,
    state: SettingsUiState,
    callbacks: SettingsCallbacks,
) {
    val self = state.isSelf(user.insz)
    val since = state.openShifts[user.insz]
    val colors = PiliTheme.colors
    Column(Modifier.fillMaxWidth().testTag("worker_" + user.insz)) {
        Row(
            Modifier.fillMaxWidth().heightIn(min = 72.dp),
            horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceMd),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Avatar(avatarInitial(user.name))
            Column(Modifier.weight(1f)) {
                Text(
                    user.name,
                    style =
                        PiliTheme.typography.body.copy(
                            fontWeight = PiliTheme.typography.weightBold,
                            fontSize = PiliTheme.typography.sizeLg,
                        ),
                    color = colors.textPrimary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    if (user.presenceOnly) {
                        vueText("role_presence")
                    } else {
                        vueText("role_" + user.role.name.lowercase()) + " · " +
                            vueText(if (user.hasPin) "settings_pin_set" else "settings_pin_missing")
                    },
                    style = PiliTheme.typography.body,
                    color = if (user.hasPin || user.presenceOnly) colors.textSecondary else colors.accentWarning,
                    modifier = Modifier.testTag("worker_" + user.insz + "_meta"),
                )
                ShiftState(user.insz, since)
            }
            GapRow {
                if (state.isManager && !self) PresenceButton(user, since != null, state, callbacks)
                if (!user.presenceOnly) {
                    val pinTag = "worker_" + user.insz + "_pin"
                    ActionButton(vueText("settings_pin_button"), { callbacks.onPin(user) }, Modifier.testTag(pinTag))
                }
                if (!self) {
                    ActionButton(
                        vueText("deactivate"),
                        { callbacks.onDeactivate(user.insz) },
                        Modifier.testTag("worker_" + user.insz + "_deactivate"),
                    )
                }
            }
        }
        if (state.showBadges) {
            WorkerBadgeLine(
                user.insz,
                state.badgeOf(user.insz)?.linkedAt,
                Modifier.padding(start = AvatarSize + PiliTheme.dimens.spaceMd, bottom = PiliTheme.dimens.spaceSm),
            ) { callbacks.badge.onEmployee(user) }
        }
        Hairline()
    }
}

/** "En service depuis HH:MM" (Brussels time of [since]) or "Hors service". */
@Composable
private fun ShiftState(
    insz: String,
    since: String?,
) {
    val colors = PiliTheme.colors
    Text(
        if (since == null) {
            vueText("settings_off_shift")
        } else {
            vueText("settings_on_shift_since", "time" to PosDateTime.formatTimestamp(since, PosDateTime::formatTime))
        },
        style = PiliTheme.typography.body,
        color = if (since == null) colors.textSecondary else colors.textPrimary,
        modifier = Modifier.testTag("worker_" + insz + "_presence"),
    )
}

/** "Arrivée" when [onShift] is false, "Départ" when true; off while the FDM is down, in training or a call runs. */
@Composable
private fun PresenceButton(
    user: User,
    onShift: Boolean,
    state: SettingsUiState,
    callbacks: SettingsCallbacks,
) {
    val suffix = if (onShift) "_presence_out" else "_presence_in"
    ActionButton(
        vueText(if (onShift) "settings_presence_out" else "settings_presence_in"),
        { callbacks.onPresence(user) },
        Modifier.testTag("worker_" + user.insz + suffix),
        enabled = state.presenceBlock == null && state.presenceBusy == null,
    )
}

@Composable
private fun AddEmployeeForm(
    form: NewEmployeeForm,
    callbacks: SettingsCallbacks,
) {
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        SectionLabel(vueText("add"))
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm)) {
            SettingsTextField(
                value = form.name,
                onValueChange = callbacks.onNewName,
                placeholder = vueText("settings_name_placeholder"),
                modifier = Modifier.weight(1f).testTag("settings_new_name"),
                kind = KeypadKind.Text(maxLen = EMPLOYEE_NAME_MAX, symbols = KeypadSymbols.Name, space = true, caseToggle = true),
            )
            SettingsTextField(
                value = form.insz,
                onValueChange = callbacks.onNewInsz,
                placeholder = vueText("settings_insz_hint"),
                modifier = Modifier.weight(1f).testTag("settings_new_insz"),
                mono = true,
                numeric = true,
                kind = KeypadKind.Number(maxDigits = INSZ_DIGITS, exactDigits = INSZ_DIGITS),
            )
        }
        SegmentedControl(
            options = NewRole.entries.map { Triple(it, it.code, vueText(it.labelKey)) },
            selected = form.role,
            onSelect = callbacks.onNewRole,
            tag = "settings_role",
            height = RoleSegmentHeight,
        )
        if (form.error != null) {
            Text(
                form.error,
                style = PiliTheme.typography.body,
                color = PiliTheme.colors.accentDanger,
                modifier = Modifier.testTag("settings_add_error"),
            )
        }
        ActionButton(
            vueText("settings_add_employee"),
            callbacks.onAddEmployee,
            Modifier.fillMaxWidth().heightIn(min = RowHeight).testTag("settings_add"),
        )
    }
}

// ── Column 3: information, HubRise switch, deliveries ─────────────

@Composable
private fun InfoPanel(info: PosSettings?) {
    Panel(modifier = Modifier.testTag("settings_info")) {
        PanelTitle(vueText("info"))
        if (info != null) {
            Column(Modifier.fillMaxWidth()) {
                InfoRow(vueText("settings_pos_id_label"), info.posId)
                InfoRow(vueText("settings_terminal_label"), info.terminalId)
                InfoRow(vueText("settings_restaurant_label"), info.restaurantName)
                InfoRow(vueText("settings_fdm_label"), info.fdmUrl)
                InfoRow(vueText("settings_printer_label"), info.printerAddress ?: vueText("printer_none"))
                InfoRow(uiText(R.string.ui_eft_terminal_label), paymentTerminalLabel(info.paymentTerminal))
                InfoRow(vueText("settings_scale_label"), vueText(if (info.scaleConfigured) "settings_scale_on" else "settings_scale_none"))
            }
        }
    }
}

/** The HubRise switch (`IntegrationSwitch.vue`): its state, the button, the settle-first note and the log. */
@Composable
private fun IntegrationPanel(
    hubrise: HubriseSwitchState,
    onToggle: () -> Unit,
) {
    val colors = PiliTheme.colors
    Panel(modifier = Modifier.testTag("integration_switch")) {
        PanelTitle(vueText("integrations_title"))
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
            GapRow(Modifier.weight(1f)) {
                Text(
                    vueText("online_orders_title"),
                    style = PiliTheme.typography.title.copy(fontSize = PiliTheme.typography.sizeLg),
                    color = colors.textPrimary,
                )
                StatusPill(
                    vueText(if (hubrise.enabled) "integrations_on" else "integrations_off"),
                    if (hubrise.enabled) colors.accentSuccess else colors.textSecondary,
                    Modifier.testTag("integration_pill"),
                )
            }
            ActionButton(
                vueText(if (hubrise.enabled) "integrations_turn_off" else "integrations_turn_on"),
                onToggle,
                Modifier.testTag("integration_toggle"),
                enabled = !hubrise.busy,
                variant = if (hubrise.enabled) PiliButtonVariant.Secondary else PiliButtonVariant.Primary,
            )
        }
        PanelText(vueText("integrations_hubrise_text"))
        if (hubrise.onlineOrdersOpen > 0L) {
            PanelText(
                vueText("integrations_settle_first", "count" to hubrise.onlineOrdersOpen),
                Modifier.testTag("integration_settle"),
                color = colors.accentWarning,
            )
        }
        if (hubrise.log.isNotEmpty()) {
            Column(
                Modifier.fillMaxWidth().testTag("integration_log"),
                verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceXs),
            ) {
                SectionLabel(vueText("integrations_log"))
                hubrise.log.take(LOG_SHOWN).forEachIndexed { index, change -> LogLine(index, change) }
            }
        }
    }
}

@Composable
private fun LogLine(
    index: Int,
    change: SwitchChange,
) {
    val who =
        if (change.source == "admin") {
            vueText("integrations_source_admin", "who" to (change.changedBy ?: ""))
        } else {
            vueText("integrations_source_config")
        }
    Row(
        modifier = Modifier.semantics(mergeDescendants = true) {}.testTag("integration_log_$index"),
        horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm),
    ) {
        val style = PiliTheme.typography.figure.copy(fontSize = PiliTheme.typography.sizeSm)
        Text(
            PosDateTime.formatTimestamp(change.changedAt, PosDateTime::formatDayTime),
            style = style,
            color = PiliTheme.colors.textSecondary,
        )
        Text(vueText(if (change.enabled) "integrations_on" else "integrations_off"), style = style, color = PiliTheme.colors.textPrimary)
        Text(who, style = style, color = PiliTheme.colors.textSecondary)
    }
}

/** The ticket deliveries (`.deliveries-section`): the mail status pills, then the last deliveries, times in Brussels. */
@Composable
private fun DeliveriesPanel(
    deliveries: List<DeliveryView>,
    loading: Boolean,
    mail: MailStatus?,
    onReload: () -> Unit,
) {
    val colors = PiliTheme.colors
    Panel(modifier = Modifier.heightIn(max = DeliveriesMaxHeight).testTag("settings_deliveries")) {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
            PanelTitle(vueText("settings_email_title"), Modifier.weight(1f))
            ActionButton(vueText("delivery_settings_refresh"), onReload, Modifier.testTag("deliveries_refresh"), enabled = !loading)
        }
        Row(horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm)) {
            val configured = mail?.configured == true
            StatusPill(
                vueText(if (configured) "delivery_settings_configured" else "delivery_settings_not_configured"),
                if (configured) colors.accentSuccess else colors.accentWarning,
                Modifier.testTag("mail_status_configured"),
            )
            if (configured) {
                val reachable = mail?.reachable == true
                StatusPill(
                    vueText(if (reachable) "delivery_settings_reachable" else "delivery_settings_unreachable"),
                    if (reachable) colors.accentSuccess else colors.accentDanger,
                    Modifier.testTag("mail_status_reachable"),
                )
            }
        }
        if (deliveries.isEmpty()) {
            PanelText(vueText("delivery_settings_empty"), Modifier.testTag("deliveries_empty"))
        } else {
            Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState())) {
                deliveries.forEach { DeliveryLine(it) }
            }
        }
    }
}

@Composable
private fun DeliveryLine(delivery: DeliveryView) {
    val colors = PiliTheme.colors
    val statusColor =
        when (delivery.status) {
            "sent", "fallback_printed" -> colors.accentSuccess
            "failed" -> colors.accentDanger
            "sending", "pending" -> colors.accentWarning
            else -> colors.textSecondary
        }
    val small = PiliTheme.typography.figure.copy(fontSize = PiliTheme.typography.sizeSm)
    Column(Modifier.fillMaxWidth().padding(vertical = 12.dp).testTag("delivery_" + delivery.id)) {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
            Text(
                delivery.recipientHint,
                style = PiliTheme.typography.figure.copy(fontWeight = PiliTheme.typography.weightBold),
                color = colors.textPrimary,
            )
            Text(
                vueText("delivery_status_" + delivery.status),
                style = PiliTheme.typography.label,
                color = statusColor,
                modifier = Modifier.testTag("delivery_" + delivery.id + "_status"),
            )
        }
        Row(horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceMd)) {
            Text(
                PosDateTime.formatTimestamp(delivery.createdAt, PosDateTime::formatDayTime),
                style = small,
                color = colors.textSecondary,
                modifier = Modifier.testTag("delivery_" + delivery.id + "_date"),
            )
            Text(vueText("delivery_attempts") + ": " + delivery.attempts, style = small, color = colors.textSecondary)
        }
        if (delivery.lastError != null) {
            Text(
                vueText("delivery_last_error") + ": " + delivery.lastError,
                style = small,
                color = colors.accentDanger,
                modifier = Modifier.testTag("delivery_" + delivery.id + "_error"),
            )
        }
        Hairline()
    }
}

// ── Dialogs ───────────────────────────────────────────────────────

/**
 * The dialogs of the settings screen, drawn in the scaffold's overlay slot (PD214): the PIN dialogs of the PIN
 * flow (own PIN, another employee's, a new manager's) and the confirmation of a deactivation.
 */
@Composable
internal fun SettingsDialogs(
    state: SettingsUiState,
    pinActions: SettingsPinActions,
    deactivate: DeactivateActions,
    badge: BadgeDialogActions = BadgeDialogActions(),
    takeawayFirst: TakeawayFirstActions = TakeawayFirstActions(),
) {
    state.takeawayEntry?.let { TakeawayFirstDialog(it, takeawayFirst) }
    state.enrol?.let { enrol -> key(enrol.token != null) { BadgeEnrolDialog(enrol, badge) } }
    state.revokeBadge?.let { ask ->
        ConfirmDialog(
            title = vueText("badge_revoke"),
            message = vueText("badge_revoke_confirm", "name" to ask.name),
            confirmText = vueText("badge_revoke"),
            cancelText = vueText("back"),
            onConfirm = badge.onConfirmRevoke,
            onCancel = badge.onCancelRevoke,
            destructive = true,
            modifier = Modifier.testTag("badge_revoke_dialog"),
        )
    }
    val flow = state.pin
    if (flow != null) key(flow.stage) { SettingsPinDialog(flow, pinActions) }
    if (state.trainingPin) TrainingPinDialog(pinActions)
    val armed = state.confirmDeactivate
    if (armed != null) {
        val name = state.users.firstOrNull { it.insz == armed }?.name ?: armed
        ConfirmDialog(
            title = vueText("deactivate"),
            message = uiText(R.string.ui_settings_deactivate_message, "name" to name),
            confirmText = vueText("deactivate"),
            cancelText = vueText("back"),
            onConfirm = { deactivate.onConfirm(armed) },
            onCancel = deactivate.onCancel,
            destructive = true,
            modifier = Modifier.testTag("settings_deactivate_dialog"),
        )
    }
}

/** The manager's PIN that turns training mode on, with the hint "Les ventes suivantes ne seront pas comptées.". */
@Composable
private fun TrainingPinDialog(actions: SettingsPinActions) {
    val texts =
        PinPadTexts(
            title = vueText("pin_enter"),
            hint = vueText("settings_training_pin_hint"),
            enterPrompt = vueText("pin_enter"),
            confirmPrompt = vueText("pin_confirm"),
            mismatch = vueText("pin_mismatch"),
            cancel = vueText("back"),
            clearLabel = uiText(R.string.ui_common_numpad_clear),
            backspaceLabel = uiText(R.string.ui_common_numpad_backspace),
        )
    PinDialog(
        mode = PinMode.Verify,
        texts = texts,
        onSubmit = actions.onTrainingPin,
        describeError = actions.describeError,
        onDone = actions.onTrainingPinClose,
        onCancel = actions.onTrainingPinClose,
        modifier = Modifier.testTag("settings_training_pin_dialog"),
    )
}

@Composable
private fun SettingsPinDialog(
    flow: SettingsPinFlow,
    actions: SettingsPinActions,
) {
    val confirming = flow.stage == PinStage.ConfirmWithManager
    val texts =
        PinPadTexts(
            title = vueText("pin_enter"),
            hint = if (confirming) vueText("pin_confirm_manager") else flow.name,
            enterPrompt = vueText("pin_enter"),
            confirmPrompt = vueText("pin_confirm"),
            mismatch = vueText("pin_mismatch"),
            cancel = vueText("back"),
            clearLabel = uiText(R.string.ui_common_numpad_clear),
            backspaceLabel = uiText(R.string.ui_common_numpad_backspace),
        )
    PinDialog(
        mode = if (confirming) PinMode.Verify else PinMode.Choose,
        texts = texts,
        onSubmit = if (confirming) actions.onManagerPin else actions.onChosen,
        describeError = actions.describeError,
        // The choose dialog of another employee or of a new manager moved the flow on in onChosen: nothing to close.
        onDone = if (confirming || !flow.confirmed) actions.onDone else ({}),
        onCancel = actions.onCancel,
        modifier = Modifier.testTag("settings_pin_dialog"),
    )
}

/**
 * Link a badge to an employee (`BadgeEnrolDialog.vue`): "Présentez le badge de ..." waits for the next scan, then
 * the manager's own PIN confirms. Test tags: `badge_enrol_dialog`, `badge_enrol_cancel`, `badge_enrol_pin`.
 */
@Composable
private fun BadgeEnrolDialog(
    enrol: BadgeEnrolFlow,
    actions: BadgeDialogActions,
) {
    if (enrol.token == null) {
        PiliDialog(
            title = vueText("badge_link"),
            onDismissRequest = actions.onCancelEnrol,
            modifier = Modifier.testTag("badge_enrol_dialog"),
            actions = {
                PiliButton(
                    text = vueText("back"),
                    onClick = actions.onCancelEnrol,
                    variant = PiliButtonVariant.Secondary,
                    modifier = Modifier.testTag("badge_enrol_cancel"),
                )
            },
        ) {
            Text(
                vueText("badge_present_for", "name" to enrol.name),
                style = PiliTheme.typography.body,
                color = PiliTheme.colors.textPrimary,
                modifier = Modifier.testTag("badge_enrol_present"),
            )
        }
        return
    }
    val texts =
        PinPadTexts(
            title = vueText("pin_enter"),
            hint = vueText("pin_confirm_manager"),
            enterPrompt = vueText("pin_enter"),
            confirmPrompt = vueText("pin_confirm"),
            mismatch = vueText("pin_mismatch"),
            cancel = vueText("back"),
            clearLabel = uiText(R.string.ui_common_numpad_clear),
            backspaceLabel = uiText(R.string.ui_common_numpad_backspace),
        )
    PinDialog(
        mode = PinMode.Verify,
        texts = texts,
        onSubmit = actions.onEnrolPin,
        describeError = actions.describeError,
        onDone = actions.onEnrolDone,
        onCancel = actions.onCancelEnrol,
        modifier = Modifier.testTag("badge_enrol_pin"),
    )
}

/** "Worldline", "CCV (cloud)", "CCV (reseau local)", or "Aucun (saisie manuelle)" for a till whose cards are typed by hand. */
@Composable
internal fun paymentTerminalLabel(kind: String?): String =
    when (kind) {
        null -> uiText(R.string.ui_eft_terminal_none)
        "worldline_terminal_api" -> uiText(R.string.ui_eft_kind_worldline_terminal_api)
        "ccv_payment_api" -> uiText(R.string.ui_eft_kind_ccv_payment_api)
        "ccv_opi" -> uiText(R.string.ui_eft_kind_ccv_opi)
        else -> kind
    }

/** The longest table plan, "1-12, 20-25" and so on. */
private const val TABLE_PLAN_MAX = 120
private const val ZONE_NAMES_MAX = 120

/** The longest name of an employee typed on the keypad. */
private const val EMPLOYEE_NAME_MAX = 60

/** The digits of an INSZ (national number), kept as typed. */
private const val INSZ_DIGITS = 11
