package dev.nuagemagique.pilipos.platform.kiosk

import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.platform.PlatformBackButton
import dev.nuagemagique.pilipos.ui.components.ConfirmDialog
import dev.nuagemagique.pilipos.ui.components.PiliButton
import dev.nuagemagique.pilipos.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.ui.components.PinDialog
import dev.nuagemagique.pilipos.ui.components.PinMode
import dev.nuagemagique.pilipos.ui.components.PinPadTexts
import dev.nuagemagique.pilipos.ui.di.rememberEntryPoint
import dev.nuagemagique.pilipos.ui.text.PosUiRoot
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme

/** The exit kiosk screen (route `platform/kiosk`, manager only): an explanation, a button, a confirmation, the PIN. */
@Composable
internal fun KioskExitScreen(
    onBack: () -> Unit = {},
    graph: KioskExitEntryPoint = rememberEntryPoint<KioskExitEntryPoint>(),
) {
    val model = viewModel { KioskExitViewModel(graph.kioskExit()::confirm, graph.kioskExit()::exit) }
    val phase by model.phase.collectAsStateWithLifecycle()
    val activity = LocalActivity.current
    PosUiRoot {
        KioskExitContent(
            phase = phase,
            callbacks =
                KioskExitCallbacks(
                    onBack = onBack,
                    onAsk = model::ask,
                    onCancel = model::cancel,
                    onConfirm = model::confirm,
                    onPin = { pin -> model.submitPin(pin) { activity?.stopLockTask() } },
                    describeError = { graph.errors().text(it, graph.settings().language.value) },
                ),
        )
    }
}

/** What the operator can do on the exit kiosk screen. */
internal data class KioskExitCallbacks(
    val onBack: () -> Unit = {},
    val onAsk: () -> Unit = {},
    val onCancel: () -> Unit = {},
    val onConfirm: () -> Unit = {},
    val onPin: suspend (String) -> Unit = {},
    val describeError: (Throwable) -> String = { it.message.orEmpty() },
)

/** The stateless body of [KioskExitScreen]. */
@Composable
internal fun KioskExitContent(
    phase: KioskExitPhase,
    callbacks: KioskExitCallbacks = KioskExitCallbacks(),
) {
    val colors = PiliTheme.colors
    val dimens = PiliTheme.dimens
    val explanation = stringResource(R.string.plat_kiosk_explain)
    Box(modifier = Modifier.fillMaxSize().background(colors.bgPrimary).testTag("kiosk_exit_root")) {
        Column(
            modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(dimens.spaceLg),
            verticalArrangement = Arrangement.spacedBy(dimens.spaceMd),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(dimens.spaceMd)) {
                PlatformBackButton(onBack = callbacks.onBack, tag = "kiosk_exit_back")
                Text(text = stringResource(R.string.plat_kiosk_title), style = PiliTheme.typography.title, color = colors.textPrimary)
            }
            Text(
                explanation,
                style = PiliTheme.typography.body,
                color = colors.textSecondary,
                modifier = Modifier.testTag("kiosk_exit_explain"),
            )
            val finished = (phase as? KioskExitPhase.Finished)?.result
            if (finished != KioskExitResult.Done) {
                PiliButton(
                    text = stringResource(R.string.plat_kiosk_exit),
                    onClick = callbacks.onAsk,
                    variant = PiliButtonVariant.Danger,
                    enabled = phase == KioskExitPhase.Idle || finished is KioskExitResult.Failed,
                    modifier = Modifier.testTag("kiosk_exit_button"),
                )
            }
            Outcome(phase)
        }
    }
    if (phase == KioskExitPhase.Confirming) {
        ConfirmDialog(
            title = stringResource(R.string.plat_kiosk_confirm_title),
            message = explanation,
            confirmText = stringResource(R.string.plat_kiosk_confirm_ok),
            cancelText = stringResource(R.string.plat_kiosk_confirm_cancel),
            onConfirm = callbacks.onConfirm,
            onCancel = callbacks.onCancel,
            destructive = true,
        )
    }
    if (phase == KioskExitPhase.AskingPin) KioskPinDialog(callbacks)
}

@Composable
private fun KioskPinDialog(callbacks: KioskExitCallbacks) {
    PinDialog(
        mode = PinMode.Verify,
        texts =
            PinPadTexts(
                title = vueText("pin_enter"),
                hint = vueText("pin_confirm_manager"),
                enterPrompt = vueText("pin_enter"),
                confirmPrompt = vueText("pin_confirm"),
                mismatch = vueText("pin_mismatch"),
                cancel = vueText("back"),
                clearLabel = uiText(R.string.ui_common_numpad_clear),
                backspaceLabel = uiText(R.string.ui_common_numpad_backspace),
            ),
        onSubmit = callbacks.onPin,
        describeError = callbacks.describeError,
        // The exit started: the phase closes the pad.
        onDone = {},
        onCancel = callbacks.onCancel,
        modifier = Modifier.testTag("kiosk_exit_pin_dialog"),
    )
}

@Composable
private fun Outcome(phase: KioskExitPhase) {
    val colors = PiliTheme.colors
    val (text, tag, warning) =
        when (phase) {
            KioskExitPhase.Idle, KioskExitPhase.Confirming, KioskExitPhase.AskingPin -> return
            KioskExitPhase.Running -> Triple(stringResource(R.string.plat_kiosk_running), "kiosk_exit_running", false)
            is KioskExitPhase.Finished ->
                when (val result = phase.result) {
                    KioskExitResult.Done -> Triple(stringResource(R.string.plat_kiosk_done), "kiosk_exit_done", false)
                    is KioskExitResult.Failed ->
                        Triple(stringResource(R.string.plat_kiosk_failed, result.detail), "kiosk_exit_failed", true)
                }
        }
    Text(
        text = text,
        style = PiliTheme.typography.body,
        color = if (warning) colors.accentWarning else colors.textPrimary,
        modifier = Modifier.testTag(tag),
    )
}
