package dev.nuagemagique.pilipos.handheld

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.feature.settings.ActionButton
import dev.nuagemagique.pilipos.feature.settings.Hairline
import dev.nuagemagique.pilipos.feature.settings.Panel
import dev.nuagemagique.pilipos.feature.settings.PanelText
import dev.nuagemagique.pilipos.feature.settings.PanelTitle
import dev.nuagemagique.pilipos.feature.settings.StatusPill
import dev.nuagemagique.pilipos.ui.components.PiliButton
import dev.nuagemagique.pilipos.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.ui.format.PosDateTime
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.PairedDevice
import java.time.Instant

/**
 * The linked handhelds. Test tags: `handheld_devices`, `handheld_pair`, `handheld_pair_limit`, `handheld_linked`,
 * `handheld_devices_error`, `handheld_devices_empty`, `handheld_device_<id>`, `handheld_revoke_<id>`,
 * `handheld_show_revoked`.
 */
@Composable
internal fun DevicesPanel(
    state: HandheldUiState,
    callbacks: HandheldCallbacks,
) {
    Panel(Modifier.testTag("handheld_devices")) {
        Row(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceMd),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            PanelTitle(hhtText(R.string.hht_devices_title, state.live.size), Modifier.weight(1f))
            PiliButton(
                uiText(R.string.hht_pair),
                callbacks.onPair,
                Modifier.testTag("handheld_pair"),
                enabled = state.canPair,
            )
        }
        if (state.full) PanelText(uiText(R.string.hht_pair_limit), Modifier.testTag("handheld_pair_limit"))
        state.linked?.let {
            PanelText(hhtText(R.string.hht_pair_done, it), Modifier.testTag("handheld_linked"), PiliTheme.colors.accentSuccess)
        }
        state.refusalOf(HandheldPanel.Devices)?.let { RefusalText(it, Modifier.testTag("handheld_devices_error")) }
        if (state.live.isEmpty()) PanelText(uiText(R.string.hht_devices_empty), Modifier.testTag("handheld_devices_empty"))
        state.live.forEach { device ->
            DeviceRow(device, state.now) {
                ActionButton(
                    uiText(R.string.hht_revoke),
                    { callbacks.onRevoke(device) },
                    Modifier.testTag("handheld_revoke_${device.id}"),
                    enabled = !state.busy,
                    variant = PiliButtonVariant.DangerOutline,
                )
            }
        }
        if (state.showRevoked) state.revoked.forEach { DeviceRow(it, state.now) }
        if (state.revoked.isNotEmpty() && !state.showRevoked) {
            ActionButton(
                uiText(R.string.hht_devices_show_revoked),
                callbacks.onShowRevoked,
                Modifier.testTag("handheld_show_revoked"),
                variant = PiliButtonVariant.Ghost,
            )
        }
    }
}

@Composable
private fun DeviceRow(
    device: PairedDevice,
    now: Instant,
    action: @Composable () -> Unit = {},
) {
    val colors = PiliTheme.colors
    val typography = PiliTheme.typography
    Column(Modifier.testTag("handheld_device_${device.id}")) {
        Row(
            Modifier.fillMaxWidth().padding(vertical = PiliTheme.dimens.spaceSm),
            horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceMd),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Text(
                    device.name,
                    style = typography.body.copy(fontWeight = typography.weightBold, fontSize = typography.sizeLg),
                    color = if (device.revoked) colors.textSecondary else colors.textPrimary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                PanelText(
                    hhtText(if (device.typed) R.string.hht_device_serial_typed else R.string.hht_device_serial, device.hardwareId),
                )
                PanelText(hhtText(R.string.hht_device_paired, PosDateTime.formatTimestamp(device.pairedAt, PosDateTime::formatDate)))
            }
            SeenPill(device, now)
            action()
        }
        Hairline()
    }
}

/** Connected, last seen, never seen or removed: a word and its colour. */
@Composable
private fun SeenPill(
    device: PairedDevice,
    now: Instant,
) {
    val colors = PiliTheme.colors
    val seen = device.lastSeenAt?.let(PosDateTime::parseTimestamp)
    when {
        device.revoked -> StatusPill(uiText(R.string.hht_device_revoked), colors.textSecondary)
        seen == null -> StatusPill(uiText(R.string.hht_device_never), colors.textSecondary)
        isOnline(seen, now) -> StatusPill(uiText(R.string.hht_device_online), colors.accentSuccess)
        PosDateTime.formatDate(seen) == PosDateTime.formatDate(now) ->
            StatusPill(hhtText(R.string.hht_device_seen, PosDateTime.formatTime(seen)), colors.accentWarning)
        else -> StatusPill(hhtText(R.string.hht_device_seen_on, PosDateTime.formatDayTime(seen)), colors.accentWarning)
    }
}
