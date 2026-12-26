package dev.nuagemagique.pilipos.ui.scaffold

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.lifecycle.viewmodel.compose.viewModel
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.feature.order.TablePickerDialog
import dev.nuagemagique.pilipos.feature.webshop.OnlineAlertHost
import dev.nuagemagique.pilipos.feature.webshop.OnlineAlertModel
import dev.nuagemagique.pilipos.nav.AppNavigator
import dev.nuagemagique.pilipos.ui.components.IdleLockBanner
import dev.nuagemagique.pilipos.ui.components.LateOnlineBanner
import dev.nuagemagique.pilipos.ui.components.OnlineBanner
import dev.nuagemagique.pilipos.ui.components.PinDialog
import dev.nuagemagique.pilipos.ui.components.PinMode
import dev.nuagemagique.pilipos.ui.components.PinPadTexts
import dev.nuagemagique.pilipos.ui.components.TrainingBanner
import dev.nuagemagique.pilipos.ui.components.waitingOnlineText
import dev.nuagemagique.pilipos.ui.di.rememberEntryPoint
import dev.nuagemagique.pilipos.ui.fdm.FdmBlockingVeil
import dev.nuagemagique.pilipos.ui.fdm.FdmUiState
import dev.nuagemagique.pilipos.ui.format.PosDateTime
import dev.nuagemagique.pilipos.ui.state.LocalTableLabeler
import dev.nuagemagique.pilipos.ui.state.TableLabeler
import dev.nuagemagique.pilipos.ui.text.PosUiRoot
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.time.Instant

/** How often the clock of the header is refreshed, in milliseconds (10 s in `AppHeader.vue`). */
private const val CLOCK_TICK_MS = 10_000L

/**
 * The frame of every staff screen: the header, the training banner, the lesson in progress and the idle lock countdown
 * under it and the [content], with the FDM blocking veil over the content of the sales screens (PD209: Reports, Settings
 * and the online orders stay reachable) and the [overlay] slot above everything for the dialogs of the screen (PD214).
 *
 * It takes its dependencies from [ScaffoldEntryPoint], builds [HeaderViewModel] with `viewModel { }` and performs the
 * moves the header asks for through [navigator]. It renders with the engine closed (no user, grey lights) and never
 * navigates when it starts. The theme and the texts come from [PosUiRoot], so a screen needs no wrapper of its own.
 *
 * A new online order raises its alert over the screen ([OnlineAlertModel]); during a payment it only shows in the strip
 * under the header.
 *
 * It also owns the system Back key of the screen (review P10): by default Back is the Tables button of the header
 * ([HeaderViewModel.back]: the leave guard of the order and checkout screens, nothing on Tables itself), never a pop
 * of the navigation stack that would skip the guard.
 *
 * @param onBack what Back does instead of the header's Tables move (a sub-screen going back to its parent), or null
 * @param canLeave false while the screen may not be left (a sale being signed): Back is swallowed
 */
@Composable
fun PosScaffold(
    area: HeaderArea,
    navigator: AppNavigator,
    modifier: Modifier = Modifier,
    onBack: (() -> Unit)? = null,
    canLeave: Boolean = true,
    overlay: @Composable BoxScope.() -> Unit = {},
    content: @Composable () -> Unit,
) {
    val entry = rememberEntryPoint<ScaffoldEntryPoint>()
    val model = viewModel(key = "header_" + area.name) { HeaderViewModel(entry, area) }
    val header by model.state.collectAsState()
    val fdm by entry.fdm().state.collectAsState()
    val training by entry.settings().trainingMode.collectAsState()
    val eft by entry.eft().overlay.collectAsState()
    val lights = remember(entry) { DeviceLights(GatewayLightProbe(entry.gateway())) }
    val sheet = remember { DeviceSheetState() }
    val fdmCheckedAt by entry.fdm().checkedAt.collectAsState()
    val alert =
        viewModel(key = "online_alert_" + area.name) {
            OnlineAlertModel(entry.webshop(), entry.session(), entry.settings(), popsUp = area.showsOnlineAlert)
        }
    val scope = rememberCoroutineScope()
    LaunchedEffect(model) {
        model.effects.collect {
            when (it) {
                is HeaderEffect.Navigate -> navigator.navigate(it.route)
                HeaderEffect.ToLogin -> navigator.toLogin()
            }
        }
    }
    // Registered before the content, so a dialog or a screen of the content that handles Back itself comes first.
    BackHandler {
        if (canLeave) (onBack ?: model::back).invoke()
    }
    // Nothing is accepted in training mode: the strip then leads to the board.
    val actions = headerActions(model).copy(onOnlineAlert = if (training) model::goOnlineOrders else alert::open)
    PosUiRoot {
        PosScaffoldContent(
            header = header,
            actions = actions,
            fdm = fdm,
            onCheckFdm = { scope.launch { entry.fdm().checkNow() } },
            training = training,
            clock = rememberClockText(),
            modifier = modifier,
            lesson = { LessonBannerHost(entry, header.isManager) },
            lights = {
                StatusLights(fdm, lights, header.hubriseVisible, eftPhase = eft.phase, onOpenDevice = { sheet.openKey = it })
            },
            deviceSheet = {
                DeviceStatusSheetHost(
                    sheet = sheet,
                    fdm = fdm,
                    fdmCheckedAt = fdmCheckedAt,
                    lights = lights,
                    hubriseVisible = header.hubriseVisible,
                    onCheckFdm = { scope.launch { entry.fdm().checkNow() } },
                )
            },
            overlay = {
                overlay()
                ForgottenShiftHost(entry, header.language)
                OnlineAlertHost(alert, onSeeBoard = model::goOnlineOrders)
            },
            content = content,
        )
    }
}

/** What the header's buttons do, all through [model]. */
private fun headerActions(model: HeaderViewModel): HeaderActions =
    HeaderActions(
        onTables = model::goTables,
        onNewTakeaway = model::newTakeaway,
        onOnlineOrders = model::goOnlineOrders,
        onReports = model::goReports,
        onSettings = model::goSettings,
        onLock = model::lock,
        onOpenUserMenu = model::openUserMenu,
        onCloseUserMenu = model::closeUserMenu,
        onOpenPin = model::openPin,
        onPickLanguage = model::pickLanguage,
        onEndShift = model::tapEndShift,
        onSwitchTo = model::switchTo,
        endShiftPin = EndShiftPinActions(onSubmit = model::submitEndShiftPin, onCancel = model::closeEndShiftPin),
        onMoveTable = model::openTablePicker,
        onPickTable = model::pickTable,
        onCloseTablePicker = model::closeTablePicker,
        onAddCustomer = model::openCustomer,
        onCustomerName = model::submitCustomerName,
        onCustomerPhone = model::submitCustomerPhone,
        onCloseCustomer = model::closeCustomer,
        pin =
            HeaderPinActions(
                onSubmit = model::submitPin,
                describeError = model::describeError,
                onDone = model::closePin,
                onCancel = model::closePin,
                onCurrentPin = model::submitCurrentPin,
            ),
    )

/**
 * The stateless scaffold: [PosScaffold] with its state and actions given. The veil is drawn over [content] when
 * `header.area.isSales` is true and [fdm] is blocking; the own-PIN dialog, the table picker of the table chip, the
 * [deviceSheet] of a status light and then [overlay] come above the header.
 * Test tags: `scaffold_content` (the box over which the veil lies).
 */
@Composable
@Suppress("LongParameterList") // The scaffold's whole state and its slots; a holder class would only rename them.
internal fun PosScaffoldContent(
    header: HeaderUiState,
    actions: HeaderActions,
    fdm: FdmUiState,
    onCheckFdm: () -> Unit,
    training: Boolean,
    clock: String,
    modifier: Modifier = Modifier,
    lesson: @Composable () -> Unit = {},
    lights: @Composable () -> Unit = {},
    deviceSheet: @Composable BoxScope.() -> Unit = {},
    overlay: @Composable BoxScope.() -> Unit = {},
    content: @Composable () -> Unit,
) {
    Box(modifier = modifier.fillMaxSize().background(PiliTheme.colors.bgPrimary)) {
        Column(Modifier.fillMaxSize()) {
            AppHeader(header, actions, clock, lights = lights)
            if (training) TrainingBanner()
            lesson()
            header.idleWarning?.let { IdleLockBanner(it) }
            // The board has its own alarm (O3).
            if (header.area != HeaderArea.WEBSHOP) OnlineStrip(header, onView = actions.onOnlineAlert)
            Box(Modifier.weight(1f).fillMaxSize().testTag("scaffold_content")) {
                // The zones of the plan reach the screens that only know a table number (reports lists, UX audit T1).
                val labeler = remember(header.tableZones) { TableLabeler(header.tableZones) }
                CompositionLocalProvider(LocalTableLabeler provides labeler) { content() }
                if (header.area.isSales) FdmBlockingVeil(fdm, onCheckNow = onCheckFdm)
            }
        }
        if (header.pinOpen) OwnPinDialog(header, actions.pin)
        if (header.endShiftPinOpen) EndShiftPinDialog(header.userName, actions)
        val picker = header.tablePicker
        val from = header.tableNumber
        if (picker != null && from != null) {
            TablePickerDialog(
                header.tableLabel ?: from.toString(),
                picker,
                onPick = actions.onPickTable,
                onCancel = actions.onCloseTablePicker,
            )
        }
        when (header.customerStep) {
            CustomerStep.NAME ->
                CustomerNameDialog(header.customerName.orEmpty(), actions.onCustomerName, actions.onCloseCustomer)
            CustomerStep.PHONE ->
                CustomerPhoneDialog(header.customerPhone, actions.onCustomerPhone, actions.onCloseCustomer)
            null -> Unit
        }
        deviceSheet()
        overlay()
    }
}

/** The unanswered online orders under the header: late ones first, else the ones that just arrived; nothing without any. */
@Composable
private fun OnlineStrip(
    header: HeaderUiState,
    onView: () -> Unit,
) {
    when {
        header.lateOrders > 0 -> LateOnlineBanner(header.lateOrders, onView = onView)
        header.waitingOrders > 0 -> OnlineBanner(waitingOnlineText(header.waitingOrders, header.answerBy), onView = onView)
    }
}

/**
 * The own-PIN dialog (`PinDialog.vue` without `firstLogin`): the new PIN typed twice, saved by [HeaderPinActions.onSubmit].
 * While one tap switches staff the current PIN confirms it ([HeaderPinActions.onCurrentPin]).
 */
@Composable
private fun OwnPinDialog(
    header: HeaderUiState,
    actions: HeaderPinActions,
) {
    val confirming = header.pinConfirming
    PinDialog(
        mode = if (confirming) PinMode.Verify else PinMode.Choose,
        texts = pinTexts(if (confirming) header.userName + "\n" + uiText(R.string.ui_staff_current_pin) else header.userName),
        onSubmit = if (confirming) actions.onCurrentPin else actions.onSubmit,
        describeError = actions.describeError,
        // The new PIN was only kept: the dialog goes on with the current one.
        onDone = if (confirming || !header.pinNeedsCurrent) actions.onDone else ({}),
        onCancel = actions.onCancel,
    )
}

/** The PIN that ends the shift from the user menu. Test tag: `end_shift_pin_dialog`. */
@Composable
private fun EndShiftPinDialog(
    userName: String,
    actions: HeaderActions,
) {
    PinDialog(
        mode = PinMode.Verify,
        texts = pinTexts(userName + "\n" + vueText("end_shift_hint"), title = vueText("end_shift")),
        onSubmit = actions.endShiftPin.onSubmit,
        describeError = actions.pin.describeError,
        onDone = {},
        onCancel = actions.endShiftPin.onCancel,
        modifier = Modifier.testTag("end_shift_pin_dialog"),
    )
}

@Composable
private fun pinTexts(
    hint: String,
    title: String = vueText("pin_enter"),
): PinPadTexts =
    PinPadTexts(
        title = title,
        hint = hint,
        enterPrompt = vueText("pin_enter"),
        confirmPrompt = vueText("pin_confirm"),
        mismatch = vueText("pin_mismatch"),
        cancel = vueText("back"),
        clearLabel = uiText(R.string.ui_common_numpad_clear),
        backspaceLabel = uiText(R.string.ui_common_numpad_backspace),
    )

/** The time of the header in Belgian time (`HH:mm`), refreshed every 10 s while the header is composed. */
@Composable
private fun rememberClockText(): String {
    var now by remember { mutableStateOf(Instant.now()) }
    LaunchedEffect(Unit) {
        while (true) {
            delay(CLOCK_TICK_MS)
            now = Instant.now()
        }
    }
    return PosDateTime.formatTime(now)
}
