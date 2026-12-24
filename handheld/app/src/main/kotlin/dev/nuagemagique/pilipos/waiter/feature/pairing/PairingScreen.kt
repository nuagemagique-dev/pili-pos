package dev.nuagemagique.pilipos.waiter.feature.pairing

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.LinkOff
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.i18n.UiText
import dev.nuagemagique.pilipos.waiter.i18n.errorText
import dev.nuagemagique.pilipos.waiter.i18n.txt
import dev.nuagemagique.pilipos.waiter.ui.components.BackPress
import dev.nuagemagique.pilipos.waiter.ui.components.BannerState
import dev.nuagemagique.pilipos.waiter.ui.components.BannerTone
import dev.nuagemagique.pilipos.waiter.ui.components.CenterState
import dev.nuagemagique.pilipos.waiter.ui.components.CenterText
import dev.nuagemagique.pilipos.waiter.ui.components.CenterTitle
import dev.nuagemagique.pilipos.waiter.ui.components.IconDisc
import dev.nuagemagique.pilipos.waiter.ui.components.Lead
import dev.nuagemagique.pilipos.waiter.ui.components.MainButton
import dev.nuagemagique.pilipos.waiter.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.waiter.ui.components.Screen
import dev.nuagemagique.pilipos.waiter.ui.components.Shell
import dev.nuagemagique.pilipos.waiter.ui.components.SideButton
import dev.nuagemagique.pilipos.waiter.ui.components.Spinner
import dev.nuagemagique.pilipos.waiter.ui.components.TextEntry
import dev.nuagemagique.pilipos.waiter.ui.components.WaiterHeader
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme

/** What the pairing screens can ask for. */
class PairingActions(
    val onSerial: (String) -> Unit = {},
    val onNext: () -> Unit = {},
    val onEditSerial: () -> Unit = {},
    val onAllowCamera: () -> Unit = {},
)

/** The camera, as far as the scan needs it. */
enum class CameraAccess { ALLOWED, DENIED }

/** The link to a till: serial number (P1), scan (P2), refusal (P3). [removed]: the till took this device off its list. */
@Composable
fun PairingScreen(
    shell: Shell,
    state: PairingState,
    removed: Boolean,
    camera: CameraAccess,
    actions: PairingActions,
    preview: @Composable (Modifier) -> Unit,
) {
    val canGoBack = state.typed && state.step != PairingStep.SERIAL && !state.working
    BackPress(enabled = canGoBack, onBack = actions.onEditSerial)
    val notice = BannerState(UiText(R.string.hh_unpaired_notice), BannerTone.WARNING).takeIf { removed }
    Screen(
        shell = shell,
        tableState = notice,
        header = {
            WaiterHeader(
                txt(R.string.hh_pair_title),
                subtitle = if (state.typed) txt(R.string.hh_pair_step, if (state.step == PairingStep.SERIAL) "1" else "2", "2") else null,
                lead = if (canGoBack) Lead.BACK else Lead.NOTHING,
                onBack = actions.onEditSerial,
            )
        },
        footer = { PairingFooter(state, actions) },
    ) {
        when {
            state.working ->
                CenterState {
                    Spinner()
                    CenterTitle(txt(R.string.hh_pair_working))
                }
            state.step == PairingStep.SERIAL -> SerialForm(state, actions)
            state.step == PairingStep.SCAN && camera == CameraAccess.DENIED ->
                CenterState {
                    CenterText(txt(R.string.hh_pair_camera_denied))
                    SideButton(txt(R.string.hh_pair_camera_allow), actions.onAllowCamera, Modifier.fillMaxWidth().testTag("camera_allow"))
                }
            state.step == PairingStep.SCAN ->
                Box(Modifier.weight(1f).fillMaxWidth().background(CameraGrey), contentAlignment = Alignment.Center) {
                    preview(Modifier.matchParentSize())
                    Box(Modifier.size(260.dp).border(4.dp, PiliTheme.colors.textPrimary, RoundedCornerShape(16.dp)))
                }
            else ->
                CenterState {
                    IconDisc(Icons.Outlined.LinkOff, PiliTheme.colors.accentDanger)
                    CenterTitle(txt(R.string.hh_pair_refused_title))
                    state.error?.let { CenterText(txt(errorText(it))) }
                    CenterText(txt(R.string.hh_pair_refused_help), quiet = true)
                }
        }
    }
}

@Suppress("MagicNumber")
private val CameraGrey = Color(0xFF33383B)

@Composable
private fun SerialForm(
    state: PairingState,
    actions: PairingActions,
) {
    val type = PiliTheme.typography
    val colors = PiliTheme.colors
    val body = type.body.copy(fontSize = 17.sp, lineHeight = 23.sp)
    Column(
        Modifier.verticalScroll(rememberScrollState()).padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Text(
            txt(R.string.hh_pair_serial_title),
            modifier = Modifier.padding(top = 16.dp),
            style = type.title.copy(fontSize = 24.sp),
            color = colors.textPrimary,
        )
        Text(txt(R.string.hh_pair_serial_help), style = body, color = colors.textPrimary)
        TextEntry(
            value = state.serial,
            onValue = actions.onSerial,
            hint = txt(R.string.hh_pair_serial_hint),
            modifier = Modifier.testTag("serial"),
            figures = true,
            keyboard =
                KeyboardOptions(
                    capitalization = KeyboardCapitalization.Characters,
                    autoCorrectEnabled = false,
                    imeAction = ImeAction.Next,
                ),
            onDone = actions.onNext,
        )
        Text(txt(R.string.hh_pair_serial_format), style = body.copy(fontSize = 16.sp), color = colors.textSecondary)
        Text(txt(R.string.hh_pair_serial_check), style = body.copy(fontWeight = type.weightBold), color = colors.textPrimary)
    }
}

@Composable
private fun ColumnScope.PairingFooter(
    state: PairingState,
    actions: PairingActions,
) {
    val type = PiliTheme.typography
    when {
        state.working || state.step == PairingStep.SCAN -> {
            Text(
                txt(R.string.hh_pair_scan_title),
                modifier = Modifier.padding(top = 12.dp),
                style = type.body.copy(fontSize = 22.sp, fontWeight = type.weightBold),
                color = PiliTheme.colors.textPrimary,
            )
            Text(
                txt(R.string.hh_pair_scan_help),
                modifier = Modifier.padding(bottom = 12.dp),
                style = type.body.copy(fontSize = 17.sp, lineHeight = 23.sp),
                color = PiliTheme.colors.textPrimary,
            )
        }
        state.step == PairingStep.SERIAL ->
            Row { MainButton(txt(R.string.hh_pair_next), actions.onNext, Modifier.weight(1f).testTag("serial_next"), state.serialOk) }
        else -> {
            if (state.typed) {
                SideButton(txt(R.string.hh_pair_edit_serial), actions.onEditSerial, Modifier.fillMaxWidth(), PiliButtonVariant.Ghost)
            }
            MainButton(txt(R.string.hh_pair_rescan), actions.onNext, Modifier.fillMaxWidth().testTag("rescan"))
        }
    }
}
