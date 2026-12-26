package dev.nuagemagique.pilipos.ui.scaffold

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.ui.components.PiliButton
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.CandidateMatch
import uniffi.pos_ffi.DeviceCandidate
import uniffi.pos_ffi.NetworkDevice
import uniffi.pos_ffi.NetworkDeviceState

private val DevicesMaxHeight = 320.dp

/** The light and the sheet of a device of `get_network_devices`, by its role. */
internal fun sheetKeyOf(role: String): String =
    when (role) {
        "printer" -> "ticket"
        "payment_terminal" -> "terminal"
        "fdm", "scale" -> role
        // `kitchen_printer`, `slip_printer:<id>`.
        else -> "kitchen"
    }

/**
 * Where the [devices] of a status sheet are on the network. A device that does not answer is looked for; what the
 * engine is not sure of is listed with "Utiliser" ([onUse], role and address). [gone] says that the last one chosen
 * was not there any more. Test tags: `network_<role>_address`, `network_<role>_searching`, `network_<role>_choose`,
 * `network_use_<host>`, `network_gone`.
 */
@Composable
internal fun NetworkDevices(
    devices: List<NetworkDevice>,
    busy: Boolean,
    gone: Boolean,
    onUse: (String, String) -> Unit,
) {
    val c = PiliTheme.colors
    val t = PiliTheme.typography
    if (devices.isEmpty()) return
    if (gone) {
        Text(
            vueText("err_network_device_gone"),
            style = t.body,
            color = c.accentDanger,
            modifier = Modifier.testTag("network_gone"),
        )
    }
    Column(
        Modifier.heightIn(max = DevicesMaxHeight).verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm),
    ) {
        devices.forEach { NetworkDeviceRow(it, busy, onUse) }
    }
}

@Composable
private fun NetworkDeviceRow(
    device: NetworkDevice,
    busy: Boolean,
    onUse: (String, String) -> Unit,
) {
    val c = PiliTheme.colors
    val t = PiliTheme.typography
    val where =
        listOfNotNull(
            device.name,
            device.host?.let { uiText(R.string.ui_common_network_address, "host" to it) },
            device.id?.let { uiText(R.string.ui_common_network_id, "id" to it) },
        )
    if (where.isNotEmpty()) {
        Text(
            where.joinToString(" · "),
            style = t.body.copy(fontSize = t.sizeSm),
            color = c.textSecondary,
            modifier = Modifier.testTag("network_${device.role}_address"),
        )
    }
    when (device.state) {
        NetworkDeviceState.OK -> Unit
        NetworkDeviceState.SEARCHING ->
            Text(
                uiText(R.string.ui_common_network_searching),
                style = t.body,
                color = c.textPrimary,
                modifier = Modifier.testTag("network_${device.role}_searching"),
            )
        NetworkDeviceState.CHOOSE -> {
            Text(
                uiText(R.string.ui_common_network_choose),
                style = t.body.copy(fontWeight = t.weightBold),
                color = c.textPrimary,
                modifier = Modifier.testTag("network_${device.role}_choose"),
            )
            device.candidates.forEach { CandidateRow(it, busy) { onUse(device.role, it.address) } }
        }
    }
}

@Composable
private fun CandidateRow(
    candidate: DeviceCandidate,
    busy: Boolean,
    onUse: () -> Unit,
) {
    val c = PiliTheme.colors
    val t = PiliTheme.typography
    val id = candidate.id
    val who =
        when {
            id == null -> uiText(R.string.ui_common_network_unknown)
            candidate.likeness == CandidateMatch.SAME -> uiText(R.string.ui_common_network_same, "id" to id)
            candidate.likeness == CandidateMatch.OTHER -> uiText(R.string.ui_common_network_other, "id" to id)
            else -> uiText(R.string.ui_common_network_id, "id" to id)
        }
    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(who, style = t.body.copy(fontWeight = t.weightBold), color = c.textPrimary)
            Text(candidate.host, style = t.body.copy(fontSize = t.sizeSm, fontFamily = t.familyFigures), color = c.textSecondary)
        }
        PiliButton(
            text = uiText(R.string.ui_common_network_use),
            onClick = onUse,
            enabled = !busy,
            modifier = Modifier.testTag("network_use_${candidate.host}"),
        )
    }
}
