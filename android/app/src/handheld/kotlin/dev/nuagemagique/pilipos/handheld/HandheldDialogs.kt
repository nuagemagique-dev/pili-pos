package dev.nuagemagique.pilipos.handheld

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.feature.settings.PanelText
import dev.nuagemagique.pilipos.ui.components.ConfirmDialog
import dev.nuagemagique.pilipos.ui.components.PiliButton
import dev.nuagemagique.pilipos.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.ui.components.PiliDialog
import dev.nuagemagique.pilipos.ui.components.QR_QUIET_ZONE_MODULES
import dev.nuagemagique.pilipos.ui.components.QrCanvas
import dev.nuagemagique.pilipos.ui.components.TextKeyboardDialog
import dev.nuagemagique.pilipos.ui.components.TextKeyboardSpec
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme

/** The least side of the pairing code, quiet zone included; also the place it keeps while it is made or expired. */
private const val QR_MIN_SIDE = 400
private val QrPlace = 480.dp

/** The side of one module of a code of [modules] modules: whole dp, so that the code is at least [QR_MIN_SIDE] wide. */
internal fun pairingModuleSize(modules: Int): Dp {
    val across = modules + 2 * QR_QUIET_ZONE_MODULES
    return ((QR_MIN_SIDE + across - 1) / across).dp
}

/** The dialogs of the page, drawn in the overlay of the scaffold (PD214). */
@Composable
internal fun HandheldDialogs(
    state: HandheldUiState,
    callbacks: HandheldCallbacks,
) {
    when (val question = state.question) {
        null -> Unit
        HandheldQuestion.SwitchOff ->
            Question(
                title = uiText(R.string.hht_off_title),
                message = uiText(R.string.hht_off_text),
                yes = uiText(R.string.hht_off_action),
                onAnswer = callbacks.onAnswer,
            )
        is HandheldQuestion.Revoke ->
            Question(
                title = hhtText(R.string.hht_revoke_title, question.device.name),
                message = uiText(R.string.hht_revoke_text),
                yes = uiText(R.string.hht_revoke),
                onAnswer = callbacks.onAnswer,
            )
    }
    state.resolving?.let { ResolvingDialogs(it, state.now, callbacks) }
    val pairing = state.pairing ?: return
    BackHandler(onBack = callbacks.onCancelPairing)
    if (pairing == HandheldPairing.Naming) {
        TextKeyboardDialog(
            spec =
                TextKeyboardSpec(
                    tag = "handheld_name",
                    title = uiText(R.string.hht_pair_name),
                    placeholder = uiText(R.string.hht_pair_name_hint),
                    maxLength = HANDHELD_NAME_MAX,
                    caseToggle = true,
                ),
            onConfirm = callbacks.onName,
            onCancel = callbacks.onCancelPairing,
        )
    } else {
        CodeDialog(pairing, callbacks)
    }
}

@Composable
private fun Question(
    title: String,
    message: String,
    yes: String,
    onAnswer: (Boolean) -> Unit,
) {
    BackHandler { onAnswer(false) }
    ConfirmDialog(
        title = title,
        message = message,
        confirmText = yes,
        cancelText = uiText(R.string.hht_pair_cancel),
        onConfirm = { onAnswer(true) },
        onCancel = { onAnswer(false) },
        destructive = true,
    )
}

/**
 * The pairing code with its countdown. A tap beside the card does nothing: a code is given up on purpose only. Test
 * tags: `handheld_code`, `handheld_code_left`, `handheld_code_expired`, `handheld_code_new`, `handheld_code_cancel`,
 * and `qr_canvas`.
 */
@Composable
private fun CodeDialog(
    pairing: HandheldPairing,
    callbacks: HandheldCallbacks,
) {
    val showing = pairing as? HandheldPairing.Showing
    val name = showing?.name ?: (pairing as? HandheldPairing.Preparing)?.name.orEmpty()
    PiliDialog(
        title = hhtText(R.string.hht_pair_scan, name),
        onDismissRequest = null,
        modifier = Modifier.testTag("handheld_code"),
        actions = {
            PiliButton(
                uiText(R.string.hht_pair_cancel),
                callbacks.onCancelPairing,
                Modifier.testTag("handheld_code_cancel"),
                variant = PiliButtonVariant.Secondary,
            )
            if (showing?.expired == true) {
                PiliButton(uiText(R.string.hht_pair_new), callbacks.onNewCode, Modifier.testTag("handheld_code_new"))
            }
        },
    ) {
        PanelText(uiText(R.string.hht_pair_scan_help))
        CodePlace(showing)
    }
}

@Composable
private fun ColumnScope.CodePlace(showing: HandheldPairing.Showing?) {
    val colors = PiliTheme.colors
    val typography = PiliTheme.typography
    Column(
        Modifier.fillMaxWidth().align(Alignment.CenterHorizontally),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceMd),
    ) {
        val matrix = showing?.matrix
        if (matrix != null) {
            QrCanvas(matrix, moduleSize = pairingModuleSize(matrix.size))
            Text(
                hhtText(R.string.hht_pair_expires, countdown(showing.secondsLeft)),
                style = typography.figure.copy(fontSize = typography.sizeLg),
                color = colors.textPrimary,
                modifier = Modifier.testTag("handheld_code_left"),
            )
        } else {
            Box(Modifier.size(QrPlace).background(colors.bgSurface), contentAlignment = Alignment.Center) {
                if (showing != null) {
                    Text(
                        uiText(R.string.hht_pair_expired),
                        style = typography.title,
                        color = colors.accentWarning,
                        textAlign = TextAlign.Center,
                        modifier = Modifier.testTag("handheld_code_expired"),
                    )
                }
            }
        }
    }
}
