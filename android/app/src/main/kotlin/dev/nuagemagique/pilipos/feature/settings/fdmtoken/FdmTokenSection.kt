package dev.nuagemagique.pilipos.feature.settings.fdmtoken

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.feature.settings.ActionButton
import dev.nuagemagique.pilipos.feature.settings.Panel
import dev.nuagemagique.pilipos.feature.settings.PanelText
import dev.nuagemagique.pilipos.feature.settings.PanelTitle
import dev.nuagemagique.pilipos.ui.components.TextKeypad
import dev.nuagemagique.pilipos.ui.components.TextKeypadSpec
import dev.nuagemagique.pilipos.ui.format.PosDateTime
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.FdmTokenState

/** The characters of a token besides letters and digits. */
private val TokenSymbols = listOf("-", ".", "_", "~", "+", "/", "=")

/**
 * The FDM token panel of a manager: whether there is a token, since when and by whom, and a button to enter one. The
 * token shows while it is typed (a long code cannot be typed blind) and never again: there is no field that holds it.
 * Test tags: `fdm_token_section`, `fdm_token_state`, `fdm_token_enter`, `fdm_token_saved`, `fdm_token_error`, and the
 * keypad `fdm_token_input`.
 */
@Composable
internal fun FdmTokenSection(
    state: FdmTokenUiState,
    callbacks: FdmTokenCallbacks,
    modifier: Modifier = Modifier,
) {
    val colors = PiliTheme.colors
    Panel(modifier = modifier.testTag("fdm_token_section")) {
        PanelTitle(uiText(R.string.ui_settings_fdm_token_title), Modifier)
        PanelText(uiText(R.string.ui_settings_fdm_token_note))
        state.error?.let {
            Text(it, style = PiliTheme.typography.body, color = colors.accentDanger, modifier = Modifier.testTag("fdm_token_error"))
        }
        state.stored?.let { stored ->
            Text(
                stateText(stored),
                style = PiliTheme.typography.body,
                color = colors.textPrimary,
                modifier = Modifier.testTag("fdm_token_state"),
            )
            Row(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceMd),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                ActionButton(
                    text = uiText(if (stored.present) R.string.ui_settings_fdm_token_replace else R.string.ui_settings_fdm_token_enter),
                    onClick = callbacks.onEnter,
                    enabled = !state.busy,
                    modifier = Modifier.testTag("fdm_token_enter"),
                )
                if (state.saved) {
                    Text(
                        uiText(R.string.ui_settings_fdm_token_saved),
                        style = PiliTheme.typography.body,
                        color = colors.accentSuccess,
                        modifier = Modifier.testTag("fdm_token_saved"),
                    )
                }
            }
        }
        if (state.entering) TokenKeypad(callbacks)
    }
}

@Composable
private fun stateText(stored: FdmTokenState): String {
    val at = stored.changedAt?.let(PosDateTime::parseTimestamp)?.let(PosDateTime::formatDayTime)
    return when {
        !stored.present -> uiText(R.string.ui_settings_fdm_token_none)
        !stored.entered -> uiText(R.string.ui_settings_fdm_token_installed)
        else -> uiText(R.string.ui_settings_fdm_token_entered, "date" to (at ?: "?"), "name" to (stored.changedBy ?: "?"))
    }
}

@Composable
private fun TokenKeypad(callbacks: FdmTokenCallbacks) {
    TextKeypad(
        spec =
            TextKeypadSpec(
                tag = "fdm_token_input",
                title = uiText(R.string.ui_settings_fdm_token_title),
                maxLen = FDM_TOKEN_MAX,
                symbols = TokenSymbols,
                caseToggle = true,
                hint = uiText(R.string.ui_settings_fdm_token_hint),
                showCounter = true,
                valid = { it.length >= FDM_TOKEN_MIN },
            ),
        onConfirm = callbacks.onConfirm,
        onCancel = callbacks.onCancel,
        modifier = Modifier.fillMaxSize(),
    )
}
