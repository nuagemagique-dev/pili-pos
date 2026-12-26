package dev.nuagemagique.pilipos.feature.settings.service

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

/** The waiting times offered, in minutes; 0 is "never". */
@Suppress("MagicNumber") // The list is its own explanation.
internal val WAIT_CHOICES: List<Long> = listOf(0L, 15L, 20L, 30L, 45L, 60L)

/** [WAIT_CHOICES] with the [stored] value among them, so what is in force always shows as chosen. */
internal fun waitChoices(stored: Long): List<Long> = (WAIT_CHOICES + stored).distinct().sorted()

/**
 * The panel "Service": what the order screen does after a round, and when a table on the plan counts as waiting. Test
 * tags: `service_section`, `service_back_on`, `service_back_off`, `service_wait_<minutes>`, `service_error`.
 */
@Composable
internal fun ServiceSection(
    state: ServiceUiState,
    onReturnToTables: (Boolean) -> Unit,
    onWaitMinutes: (Long) -> Unit,
    modifier: Modifier = Modifier,
) {
    Panel(modifier = modifier.testTag("service_section")) {
        PanelTitle(uiText(R.string.ui_settings_service_title))
        state.settings?.let { settings ->
            PanelText(uiText(R.string.ui_settings_service_back))
            SegmentedControl(
                options =
                    listOf(
                        Triple(true, "on", uiText(R.string.ui_settings_service_back_on)),
                        Triple(false, "off", uiText(R.string.ui_settings_service_back_off)),
                    ),
                selected = settings.returnToTables,
                onSelect = onReturnToTables,
                tag = "service_back",
            )
            PanelText(uiText(R.string.ui_settings_service_wait))
            SegmentedControl(
                options =
                    waitChoices(settings.tableWaitMinutes).map { minutes ->
                        val never = uiText(R.string.ui_settings_service_wait_never)
                        Triple(minutes, "$minutes", if (minutes == 0L) never else "$minutes")
                    },
                selected = settings.tableWaitMinutes,
                onSelect = onWaitMinutes,
                tag = "service_wait",
            )
        }
        state.error?.let {
            Text(
                text = it,
                style = PiliTheme.typography.body,
                color = PiliTheme.colors.accentDanger,
                modifier = Modifier.testTag("service_error"),
            )
        }
    }
}
