package dev.nuagemagique.pilipos.handheld

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.feature.settings.ActionButton
import dev.nuagemagique.pilipos.feature.settings.Panel
import dev.nuagemagique.pilipos.feature.settings.PanelText
import dev.nuagemagique.pilipos.feature.settings.PanelTitle
import dev.nuagemagique.pilipos.feature.settings.SegmentedControl
import dev.nuagemagique.pilipos.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.HandheldStatus

/** The track of the switch, its thumb, and the height of its row. */
private val TrackWidth = 80.dp
private val TrackHeight = 48.dp
private val ThumbSize = 40.dp
private val SwitchRowHeight = 56.dp
private const val WAITING_ALPHA = 0.4f

/**
 * The switch of the handhelds and the address of the server. Test tags: `handheld_switch`, `handheld_address`,
 * `handheld_switch_error`.
 */
@Composable
internal fun SwitchPanel(
    state: HandheldUiState,
    status: HandheldStatus,
    onSwitch: () -> Unit,
) {
    val colors = PiliTheme.colors
    Panel {
        PanelTitle(uiText(R.string.hht_title))
        PanelText(uiText(R.string.hht_intro))
        SwitchRow(on = status.enabled, enabled = !state.busy, onClick = onSwitch)
        if (status.enabled) {
            val address = status.listening
            Text(
                if (address == null) uiText(R.string.hht_not_listening) else hhtText(R.string.hht_listening, address),
                style = if (address == null) PiliTheme.typography.body else PiliTheme.typography.figure,
                color = if (address == null) colors.accentWarning else colors.textSecondary,
                modifier = Modifier.testTag("handheld_address"),
            )
        }
        state.refusalOf(HandheldPanel.Switch)?.let { RefusalText(it, Modifier.testTag("handheld_switch_error")) }
    }
}

@Composable
private fun SwitchRow(
    on: Boolean,
    enabled: Boolean,
    onClick: () -> Unit,
) {
    val colors = PiliTheme.colors
    val typography = PiliTheme.typography
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = SwitchRowHeight)
            .alpha(if (enabled) 1f else WAITING_ALPHA)
            .clickable(enabled = enabled, role = Role.Switch, onClick = onClick)
            .semantics { toggleableState = ToggleableState(on) }
            .testTag("handheld_switch"),
        horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceMd),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            uiText(R.string.hht_switch),
            style = typography.body.copy(fontWeight = typography.weightBold),
            color = colors.textPrimary,
            modifier = Modifier.weight(1f),
        )
        Text(uiText(if (on) R.string.hht_on else R.string.hht_off), style = typography.body, color = colors.textPrimary)
        Box(
            Modifier
                .size(TrackWidth, TrackHeight)
                .background(if (on) colors.accentSuccess else colors.border, RoundedCornerShape(TrackHeight / 2))
                .padding(PiliTheme.dimens.spaceXs),
            contentAlignment = if (on) Alignment.CenterEnd else Alignment.CenterStart,
        ) {
            Box(Modifier.size(ThumbSize).background(if (on) colors.textPrimary else colors.textSecondary, CircleShape))
        }
    }
}

/**
 * Who takes the card on a handheld. Worldline is not validated: its warning stays, and nobody is charged before the
 * manager accepted the trial. Test tags: `handheld_provider_<name>`, `handheld_provider_note`, `handheld_unvalidated`,
 * `handheld_accept`, `handheld_provider_error`.
 */
@Composable
internal fun ProviderPanel(
    state: HandheldUiState,
    status: HandheldStatus,
    callbacks: HandheldCallbacks,
) {
    val options =
        listOfNotNull(
            Triple(PROVIDER_NONE, PROVIDER_NONE, uiText(R.string.hht_provider_none)),
            Triple(PROVIDER_SIMULATOR, PROVIDER_SIMULATOR, uiText(R.string.hht_provider_simulator)).takeIf { status.simulatorBuild },
            Triple(PROVIDER_WORLDLINE, PROVIDER_WORLDLINE, uiText(R.string.hht_provider_worldline_tap)),
        )
    Panel {
        PanelTitle(uiText(R.string.hht_provider_title))
        SegmentedControl(options, state.provider, callbacks.onProvider, tag = "handheld_provider")
        when (state.provider) {
            PROVIDER_NONE -> PanelText(uiText(R.string.hht_provider_none_note), Modifier.testTag("handheld_provider_note"))
            PROVIDER_SIMULATOR -> PanelText(uiText(R.string.hht_provider_simulator_note), Modifier.testTag("handheld_provider_note"))
            PROVIDER_WORLDLINE -> UnvalidatedBox(state.mustAccept, enabled = !state.busy, callbacks.onAcceptTrial)
        }
        state.refusalOf(HandheldPanel.Provider)?.let { RefusalText(it, Modifier.testTag("handheld_provider_error")) }
    }
}

@Composable
private fun UnvalidatedBox(
    mustAccept: Boolean,
    enabled: Boolean,
    onAccept: () -> Unit,
) {
    val colors = PiliTheme.colors
    val typography = PiliTheme.typography
    Column(
        Modifier
            .fillMaxWidth()
            .border(2.dp, colors.accentWarning, RoundedCornerShape(PiliTheme.dimens.radiusMd))
            .padding(PiliTheme.dimens.spaceMd)
            .testTag("handheld_unvalidated"),
        verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceMd),
    ) {
        Text(
            uiText(R.string.hht_unvalidated_title),
            style = typography.body.copy(fontWeight = typography.weightBold),
            color = colors.accentWarning,
        )
        PanelText(uiText(R.string.hht_unvalidated_text), color = colors.textPrimary)
        if (mustAccept) {
            ActionButton(
                uiText(R.string.hht_unvalidated_accept),
                onAccept,
                Modifier.fillMaxWidth().testTag("handheld_accept"),
                enabled = enabled,
                variant = PiliButtonVariant.Outline,
            )
        }
    }
}
