@file:Suppress("TooManyFunctions")

package dev.nuagemagique.pilipos.handheld

import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.viewmodel.compose.viewModel
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.feature.settings.ActionButton
import dev.nuagemagique.pilipos.feature.settings.Panel
import dev.nuagemagique.pilipos.feature.settings.PanelText
import dev.nuagemagique.pilipos.nav.AppNavigator
import dev.nuagemagique.pilipos.ui.di.rememberEntryPoint
import dev.nuagemagique.pilipos.ui.scaffold.HeaderArea
import dev.nuagemagique.pilipos.ui.scaffold.PosScaffold
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme

/** Width from which the devices stand beside the settings instead of under them. */
private val WideLayoutMin = 900.dp

/** Shares of the two columns (720 and 1128 of the mock-up). */
private const val SETTINGS_SHARE = 0.39f
private const val DEVICES_SHARE = 0.61f

/** Height of the simulator banner and of a panel that is still loading. */
private val BannerHeight = 48.dp
private val LoadingHeight = 240.dp

/** The text of resource [id] with its `%1$s` filled in (the handheld texts are shared with the handheld app). */
@Composable
internal fun hhtText(
    @StringRes id: Int,
    vararg args: Any,
): String = uiText(id).format(*args)

/**
 * The route of the waiter handhelds page. The root carries the tag `handheld_root`. It reads the status only while it
 * is visible; leaving it gives up the pairing code on screen.
 */
@Composable
internal fun HandheldRoute(
    navigator: AppNavigator,
    entry: HandheldFeatureEntryPoint = rememberEntryPoint<HandheldFeatureEntryPoint>(),
) {
    val model = viewModel { HandheldViewModel(entry) }
    val state by model.state.collectAsState()
    LifecycleStartEffect(model) {
        model.startPolling()
        onStopOrDispose { model.stopPolling() }
    }
    val callbacks = callbacksOf(model, navigator)
    PosScaffold(
        HeaderArea.SETTINGS,
        navigator,
        modifier = Modifier.testTag("handheld_root"),
        onBack = navigator::back,
        overlay = { HandheldDialogs(state, callbacks) },
    ) {
        HandheldContent(state, callbacks)
    }
}

private fun callbacksOf(
    model: HandheldViewModel,
    navigator: AppNavigator,
): HandheldCallbacks =
    HandheldCallbacks(
        onBack = navigator::back,
        onRetry = model::retry,
        onSwitch = model::toggle,
        onProvider = model::pickProvider,
        onAcceptTrial = model::acceptTrial,
        onPair = { model.startPairing() },
        onName = model::confirmName,
        onNewCode = model::newCode,
        onCancelPairing = model::cancelPairing,
        onRevoke = { model.revoke(it) },
        onShowRevoked = { model.toggleRevoked() },
        onAnswer = model::answer,
        onResolving = model::resolving,
        onPin = model::confirmResolving,
        describeRefusal = model::textOf,
        onResolved = model::resolved,
    )

/**
 * The stateless page: the switch and the payment on the left, the handhelds on the right. Test tags: `handheld_page`,
 * `handheld_back`, `handheld_simulator`, `handheld_managers_only`, `handheld_loading`, `handheld_load_error`,
 * `handheld_retry`, and those of the panels.
 */
@Composable
internal fun HandheldContent(
    state: HandheldUiState,
    callbacks: HandheldCallbacks,
    modifier: Modifier = Modifier,
) {
    Column(modifier.fillMaxSize().background(PiliTheme.colors.bgPrimary).testTag("handheld_page")) {
        if (state.status?.simulatorBuild == true) SimulatorBanner()
        BoxWithConstraints(Modifier.fillMaxSize()) {
            val wide = maxWidth >= WideLayoutMin
            val gap = if (wide) PiliTheme.dimens.spaceLg else PiliTheme.dimens.spaceMd
            Column(Modifier.fillMaxSize().padding(gap), verticalArrangement = Arrangement.spacedBy(gap)) {
                ActionButton(uiText(R.string.hht_back), callbacks.onBack, Modifier.testTag("handheld_back"))
                when {
                    !state.manager -> ManagersOnly()
                    state.loadError != null -> LoadError(state.loadError, callbacks.onRetry)
                    wide -> WidePanels(state, callbacks)
                    else -> NarrowPanels(state, callbacks)
                }
            }
        }
    }
}

@Composable
private fun WidePanels(
    state: HandheldUiState,
    callbacks: HandheldCallbacks,
) {
    val gap = PiliTheme.dimens.spaceLg
    Row(Modifier.fillMaxSize(), horizontalArrangement = Arrangement.spacedBy(gap)) {
        Column(
            Modifier.weight(SETTINGS_SHARE).fillMaxHeight().verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(gap),
        ) { SettingsPanels(state, callbacks) }
        Column(Modifier.weight(DEVICES_SHARE).fillMaxHeight().verticalScroll(rememberScrollState())) {
            DevicesSlot(state, callbacks)
        }
    }
}

@Composable
private fun NarrowPanels(
    state: HandheldUiState,
    callbacks: HandheldCallbacks,
) {
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceMd),
    ) {
        SettingsPanels(state, callbacks)
        DevicesSlot(state, callbacks)
    }
}

@Composable
private fun SettingsPanels(
    state: HandheldUiState,
    callbacks: HandheldCallbacks,
) {
    if (state.status == null) {
        LoadingPanel(Modifier.testTag("handheld_loading"))
        LoadingPanel()
    } else {
        SwitchPanel(state, state.status, callbacks.onSwitch)
        ProviderPanel(state, state.status, callbacks)
    }
}

@Composable
private fun DevicesSlot(
    state: HandheldUiState,
    callbacks: HandheldCallbacks,
) {
    if (state.status == null) {
        LoadingPanel()
    } else {
        Column(verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceLg)) {
            PaymentsPanel(state, callbacks)
            DevicesPanel(state, callbacks)
        }
    }
}

/** The grey place of a panel whose answer is not here yet. */
@Composable
private fun LoadingPanel(modifier: Modifier = Modifier) {
    val shape = RoundedCornerShape(PiliTheme.dimens.radiusLg)
    Box(modifier.fillMaxWidth().height(LoadingHeight).background(PiliTheme.colors.bgSecondary, shape))
}

@Composable
private fun LoadError(
    text: String,
    onRetry: () -> Unit,
) {
    Panel {
        RefusalText(text, Modifier.testTag("handheld_load_error"))
        ActionButton(uiText(R.string.hht_retry), onRetry, Modifier.testTag("handheld_retry"))
    }
}

@Composable
private fun ManagersOnly() {
    Panel(Modifier.testTag("handheld_managers_only")) { PanelText(vueText("err_forbidden")) }
}

/** A refusal, in red. */
@Composable
internal fun RefusalText(
    text: String,
    modifier: Modifier = Modifier,
) {
    Text(text, style = PiliTheme.typography.body, color = PiliTheme.colors.accentDanger, modifier = modifier)
}

@Composable
private fun SimulatorBanner() {
    val typography = PiliTheme.typography
    Box(
        Modifier
            .fillMaxWidth()
            .height(BannerHeight)
            .background(PiliTheme.colors.accentInfo)
            .testTag("handheld_simulator"),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            uiText(R.string.hht_simulator_banner),
            style = typography.body.copy(fontWeight = typography.weightBold),
            color = PiliTheme.colors.textOnAccent,
            textAlign = TextAlign.Center,
            maxLines = 1,
        )
    }
}
