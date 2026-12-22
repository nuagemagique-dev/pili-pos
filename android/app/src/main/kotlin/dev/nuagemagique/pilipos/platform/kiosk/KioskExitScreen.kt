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
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import dagger.hilt.android.EntryPointAccessors
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.platform.PlatformBackButton
import dev.nuagemagique.pilipos.ui.components.ConfirmDialog
import dev.nuagemagique.pilipos.ui.components.PiliButton
import dev.nuagemagique.pilipos.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.ui.theme.PiliTheme

@Composable
private fun rememberKioskExitViewModel(): KioskExitViewModel {
    val appContext = LocalContext.current.applicationContext
    val graph = remember(appContext) { EntryPointAccessors.fromApplication(appContext, KioskExitEntryPoint::class.java) }
    return viewModel { KioskExitViewModel(graph.kioskExit()::exit) }
}

/** The exit kiosk screen (route `platform/kiosk`, manager only): an explanation, a button, a confirmation. */
@Composable
fun KioskExitScreen(
    onBack: () -> Unit = {},
    viewModel: KioskExitViewModel = rememberKioskExitViewModel(),
) {
    val phase by viewModel.phase.collectAsStateWithLifecycle()
    val activity = LocalActivity.current
    KioskExitContent(
        phase = phase,
        onBack = onBack,
        onAsk = viewModel::ask,
        onCancel = viewModel::cancel,
        onConfirm = { viewModel.confirm { activity?.stopLockTask() } },
    )
}

/** The stateless body of [KioskExitScreen]. */
@Composable
internal fun KioskExitContent(
    phase: KioskExitPhase,
    onBack: () -> Unit = {},
    onAsk: () -> Unit = {},
    onCancel: () -> Unit = {},
    onConfirm: () -> Unit = {},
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
                PlatformBackButton(onBack = onBack, tag = "kiosk_exit_back")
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
                    onClick = onAsk,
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
            onConfirm = onConfirm,
            onCancel = onCancel,
            destructive = true,
        )
    }
}

@Composable
private fun Outcome(phase: KioskExitPhase) {
    val colors = PiliTheme.colors
    val (text, tag, warning) =
        when (phase) {
            KioskExitPhase.Idle, KioskExitPhase.Confirming -> return
            KioskExitPhase.Running -> Triple(stringResource(R.string.plat_kiosk_running), "kiosk_exit_running", false)
            is KioskExitPhase.Finished ->
                when (val result = phase.result) {
                    KioskExitResult.Done -> Triple(stringResource(R.string.plat_kiosk_done), "kiosk_exit_done", false)
                    KioskExitResult.NotManager -> Triple(stringResource(R.string.plat_kiosk_not_manager), "kiosk_exit_not_manager", true)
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
