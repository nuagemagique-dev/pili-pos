@file:Suppress("TooManyFunctions")

package dev.nuagemagique.pilipos.feature.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.ui.components.KeypadKind
import dev.nuagemagique.pilipos.ui.components.KeypadSymbols
import dev.nuagemagique.pilipos.ui.format.PosDateTime
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.Channel
import uniffi.pos_ffi.OnlineOrdersStatus

/** Height of the text fields and primary buttons of the panel. */
private val ControlHeight = 56.dp

/** Everything the operator can do in the online orders panel. */
internal data class HubriseCallbacks(
    val onPull: () -> Unit = {},
    val onExport: () -> Unit = {},
    val onChannelKind: (Channel, String) -> Unit = { _, _ -> },
    val onChannelCharge: (Channel, String) -> Unit = { _, _ -> },
    val onNewChannel: (String) -> Unit = {},
    val onAddChannel: () -> Unit = {},
)

/**
 * The online orders panel of the settings screen (`HubriseSettings.vue`), shown while the integration is on or
 * online orders are still to settle. The orders come through pili-api; the POS never talks to HubRise itself.
 * Set up: the last pull, the health banners, "Actualiser les commandes", the catalog export (manager) and the
 * channels (manager). Not set up: the installer's note. [pendingCount] is the online orders still waiting for
 * staff (the header's "En ligne" counter). Test tags: `hubrise_section`, `hubrise_status`, `hubrise_pending`,
 * `hubrise_help`, `hubrise_last_pull`, `hubrise_auth_error`, `hubrise_pull_error`, `hubrise_parked`,
 * `hubrise_outbox`, `hubrise_failed`, `hubrise_pull`, `catalog_exported_at`, `catalog_export_error`,
 * `catalog_export_issues`, `catalog_export`, `hubrise_channels`, `channel_<name>`, `channel_<name>_kind_<kind>`,
 * `channel_<name>_charge_<policy>`, `hubrise_new_channel`, `hubrise_add_channel`, `hubrise_error`.
 */
@Composable
internal fun HubriseSection(
    state: HubriseUiState,
    pendingCount: Int,
    callbacks: HubriseCallbacks,
    modifier: Modifier = Modifier,
) {
    val colors = PiliTheme.colors
    Panel(modifier = modifier.testTag("hubrise_section")) {
        PanelTitle(vueText("online_orders_title"))
        Row(horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm)) {
            val (label, color) =
                when (state.linkState) {
                    LinkState.OFF -> vueText("online_orders_not_set_up") to colors.textSecondary
                    LinkState.OK -> vueText("online_orders_link_ok") to colors.accentSuccess
                    LinkState.WARN -> vueText("online_orders_link_problem") to colors.accentWarning
                    LinkState.ERR -> vueText("online_orders_link_problem") to colors.accentDanger
                }
            StatusPill(label, color, Modifier.testTag("hubrise_status"))
            if (state.configured) {
                StatusPill(
                    vueText("settings_hubrise_pending", "count" to pendingCount),
                    if (pendingCount > 0) colors.accentWarning else colors.textSecondary,
                    Modifier.testTag("hubrise_pending"),
                )
            }
        }
        val status = state.status
        if (status != null && !status.configured) {
            Box(Modifier.testTag("hubrise_help")) { PanelText(vueText("online_orders_setup_help")) }
        }
        if (status != null && status.configured) LinkBody(state, status, callbacks)
        if (state.error != null) {
            Text(state.error, style = PiliTheme.typography.body, color = colors.accentDanger, modifier = Modifier.testTag("hubrise_error"))
        }
    }
}

@Composable
private fun LinkBody(
    state: HubriseUiState,
    status: OnlineOrdersStatus,
    callbacks: HubriseCallbacks,
) {
    val lastPull = status.sync.lastOkAt
    Column(Modifier.fillMaxWidth().testTag("hubrise_last_pull")) {
        InfoRow(
            vueText("online_orders_last_pull"),
            if (lastPull != null) PosDateTime.formatTimestamp(lastPull, PosDateTime::formatDayTime) else vueText("online_orders_never"),
        )
    }
    HealthBanners(status)
    ActionButton(
        vueText("online_orders_pull"),
        callbacks.onPull,
        Modifier.fillMaxWidth().heightIn(min = ControlHeight).testTag("hubrise_pull"),
        enabled = !state.pulling,
    )
    if (state.isManager) {
        CatalogExportBlock(state, status, callbacks)
        ChannelsBlock(state, callbacks)
    }
}

/** The health notes of the link: token refused, last pull failed, refused updates, backlog, unreadable orders. */
@Composable
private fun HealthBanners(status: OnlineOrdersStatus) {
    if (status.authError) {
        Banner(vueText("online_orders_auth"), error = true, tag = "hubrise_auth_error")
    } else {
        status.sync.lastError?.let { Banner(vueText("online_orders_pull_failed") + " · " + it, error = false, tag = "hubrise_pull_error") }
    }
    if (status.outbox.parked > 0L) {
        Banner(vueText("hubrise_health_parked", "count" to status.outbox.parked), error = true, tag = "hubrise_parked")
    }
    if (status.outbox.pending > 0L && status.outboxError != null) {
        Banner(vueText("hubrise_health_outbox", "count" to status.outbox.pending), error = false, tag = "hubrise_outbox")
    }
    if (status.failedOrders > 0L) {
        Banner(vueText("online_orders_failed", "count" to status.failedOrders), error = true, tag = "hubrise_failed")
    }
}

/** A note on the Ardoise fill; in red text when it reports a fault. */
@Composable
private fun Banner(
    text: String,
    error: Boolean,
    tag: String,
) {
    val colors = PiliTheme.colors
    Text(
        text,
        style = PiliTheme.typography.body,
        color = if (error) colors.accentDanger else colors.textPrimary,
        modifier =
            Modifier
                .fillMaxWidth()
                .background(colors.bgSurface, RoundedCornerShape(PiliTheme.dimens.radiusSm))
                .padding(PiliTheme.dimens.spaceSm)
                .testTag(tag),
    )
}

/** The catalog export (manager): sent by hand only, the menu stays the POS's own. */
@Composable
private fun CatalogExportBlock(
    state: HubriseUiState,
    status: OnlineOrdersStatus,
    callbacks: HubriseCallbacks,
) {
    SectionLabel(vueText("catalog_export_title"))
    PanelText(vueText("catalog_export_help"))
    val exportedAt = status.sync.catalogExportedAt
    Column(Modifier.fillMaxWidth().testTag("catalog_exported_at")) {
        InfoRow(
            vueText("catalog_export_last"),
            if (exportedAt != null) PosDateTime.formatTimestamp(exportedAt, PosDateTime::formatDayTime) else vueText("online_orders_never"),
        )
    }
    status.sync.catalogExportError?.let {
        Banner(vueText("catalog_export_failed") + " · " + it, error = true, tag = "catalog_export_error")
    }
    val last = state.lastExport
    if (last != null && last.issueCount > 0L) {
        Column(
            Modifier
                .fillMaxWidth()
                .background(PiliTheme.colors.bgSurface, RoundedCornerShape(PiliTheme.dimens.radiusSm))
                .padding(PiliTheme.dimens.spaceSm)
                .testTag("catalog_export_issues"),
        ) {
            Text(
                vueText("catalog_export_issues", "count" to last.issueCount),
                style = PiliTheme.typography.body,
                color = PiliTheme.colors.textPrimary,
            )
            last.issues.forEach { issue ->
                Text(
                    issue.message + (issue.key?.let { " · $it" } ?: ""),
                    style = PiliTheme.typography.figure,
                    color = PiliTheme.colors.textSecondary,
                )
            }
        }
    }
    ActionButton(
        vueText("catalog_export_action"),
        callbacks.onExport,
        Modifier.fillMaxWidth().heightIn(min = ControlHeight).testTag("catalog_export"),
        enabled = !state.exporting,
    )
}

/** The channels (manager): how each one is signed, and the field to add one. */
@Composable
private fun ChannelsBlock(
    state: HubriseUiState,
    callbacks: HubriseCallbacks,
) {
    SectionLabel(vueText("hubrise_channels_title"))
    Column(Modifier.fillMaxWidth().testTag("hubrise_channels"), verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm)) {
        state.channels.forEach { channel -> ChannelLine(channel, callbacks) }
    }
    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        SettingsTextField(
            value = state.newChannel,
            onValueChange = callbacks.onNewChannel,
            placeholder = vueText("hubrise_channel_name"),
            modifier = Modifier.weight(1f).testTag("hubrise_new_channel"),
            kind = KeypadKind.Text(maxLen = CHANNEL_NAME_MAX, symbols = KeypadSymbols.Code, space = true, caseToggle = true),
        )
        ActionButton(
            vueText("hubrise_channel_add"),
            callbacks.onAddChannel,
            Modifier.testTag("hubrise_add_channel"),
            enabled = state.newChannel.isNotBlank(),
        )
    }
}

@Composable
private fun ChannelLine(
    channel: Channel,
    callbacks: HubriseCallbacks,
) {
    Column(
        Modifier.fillMaxWidth().testTag("channel_" + channel.channel),
        verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceXs),
    ) {
        Text(channel.channel, style = PiliTheme.typography.figure, color = PiliTheme.colors.textPrimary)
        SegmentedControl(
            options =
                listOf(
                    Triple(ChannelKind.PLATFORM, ChannelKind.PLATFORM, vueText("hubrise_channel_platform") + " · " + ChannelPayment.APP),
                    Triple(ChannelKind.WEBSHOP, ChannelKind.WEBSHOP, vueText("hubrise_channel_webshop") + " · " + ChannelPayment.ONLINE),
                ),
            selected = channel.kind,
            onSelect = { callbacks.onChannelKind(channel, it) },
            tag = "channel_" + channel.channel + "_kind",
            height = RoleSegmentHeight,
        )
        SegmentedControl(
            options =
                listOf(
                    Triple(ChargePolicy.INCLUDE, ChargePolicy.INCLUDE, vueText("hubrise_channel_charges_include")),
                    Triple(ChargePolicy.EXCLUDE, ChargePolicy.EXCLUDE, vueText("hubrise_channel_charges_exclude")),
                ),
            selected = channel.chargePolicy,
            onSelect = { callbacks.onChannelCharge(channel, it) },
            tag = "channel_" + channel.channel + "_charge",
            height = RoleSegmentHeight,
        )
    }
}

/** The longest name of a new channel. */
private const val CHANNEL_NAME_MAX = 40
