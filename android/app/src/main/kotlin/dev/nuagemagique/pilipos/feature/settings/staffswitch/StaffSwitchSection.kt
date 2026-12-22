package dev.nuagemagique.pilipos.feature.settings.staffswitch

import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.feature.settings.Panel
import dev.nuagemagique.pilipos.feature.settings.PanelText
import dev.nuagemagique.pilipos.feature.settings.PanelTitle
import dev.nuagemagique.pilipos.feature.settings.SegmentedControl
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme

/**
 * The panel "Changer de personne d'un appui" (off by default): what it does, off or on, and what still asks for the
 * PIN. Test tags: `staff_switch_section`, `staff_switch_off`, `staff_switch_on`, `staff_switch_error`.
 */
@Composable
internal fun StaffSwitchSection(
    state: StaffSwitchUiState,
    onEnabled: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
) {
    Panel(modifier = modifier.testTag("staff_switch_section")) {
        PanelTitle(uiText(R.string.ui_staff_title))
        PanelText(uiText(R.string.ui_staff_note))
        SegmentedControl(
            options =
                listOf(
                    Triple(false, "off", uiText(R.string.ui_staff_off)),
                    Triple(true, "on", uiText(R.string.ui_staff_on)),
                ),
            selected = state.enabled,
            onSelect = onEnabled,
            tag = "staff_switch",
        )
        PanelText(uiText(R.string.ui_staff_note_pin))
        state.error?.let {
            Text(
                text = it,
                style = PiliTheme.typography.body,
                color = PiliTheme.colors.accentDanger,
                modifier = Modifier.testTag("staff_switch_error"),
            )
        }
    }
}
