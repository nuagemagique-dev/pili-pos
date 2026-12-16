@file:Suppress("TooManyFunctions")

package dev.nuagemagique.pilipos.feature.settings.menusync

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.feature.settings.ActionButton
import dev.nuagemagique.pilipos.feature.settings.InfoRow
import dev.nuagemagique.pilipos.feature.settings.Panel
import dev.nuagemagique.pilipos.feature.settings.PanelText
import dev.nuagemagique.pilipos.feature.settings.PanelTitle
import dev.nuagemagique.pilipos.feature.settings.SectionLabel
import dev.nuagemagique.pilipos.feature.settings.StatusPill
import dev.nuagemagique.pilipos.ui.text.LocalMessageCatalog
import dev.nuagemagique.pilipos.ui.text.LocalUiLanguage
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.CatalogSyncStatus
import uniffi.pos_ffi.RefusedChange
import uniffi.pos_ffi.WaitingEntry

/** Height of the sync button (64 in `CatalogSyncPanel.vue`). */
private val SyncButtonHeight = 64.dp

/** Height of the retry button. */
private val RetryHeight = 48.dp

/** Side and stroke of the small spinners. */
private val SpinnerSize = 20.dp
private val SpinnerStroke = 2.dp

/** Everything the manager can do in the menu sync panel. */
internal data class MenuSyncCallbacks(
    val onSyncNow: () -> Unit = {},
    val onRetry: () -> Unit = {},
)

/**
 * The menu sync panel of the settings screen (`CatalogSyncPanel.vue`): the state of the two-way sync with the Pili
 * dashboard, the last sync, the banners, "Synchroniser le menu", the last publish to the platforms, the entries
 * waiting for a link and the changes that did not take. Drawn only when [MenuSyncUiState.shown]; while the status
 * is not read yet a loading row shows, when it cannot be read its error with a retry. Test tags: `menu_sync_panel`,
 * `menu_sync_loading`, `menu_sync_load_error`, `menu_sync_retry`, `menu_sync_state`, `menu_sync_pending`,
 * `menu_sync_last`, `menu_sync_error`, `menu_sync_held`, `menu_sync_rejected`, `menu_sync_waiting_link`,
 * `menu_sync_now`, `menu_sync_publish`, `menu_sync_publish_state`, `menu_sync_publish_by`, `menu_sync_waiting_keys`,
 * `menu_sync_refused`, `menu_sync_refused_<index>`, `menu_sync_refused_at`.
 */
@Composable
internal fun MenuSyncSection(
    state: MenuSyncUiState,
    callbacks: MenuSyncCallbacks,
    modifier: Modifier = Modifier,
) {
    val texts = rememberSyncTexts()
    Panel(modifier = modifier.testTag("menu_sync_panel")) {
        PanelTitle(vueText("menu_sync_title"))
        PanelText(vueText("menu_sync_help"))
        state.loadError?.let { LoadError(it, callbacks.onRetry) }
        val status = state.status
        if (status == null && state.loadError == null) Loading()
        if (status != null) Body(state, status, texts, callbacks)
    }
}

@Composable
private fun rememberSyncTexts(): SyncTexts {
    val catalog = LocalMessageCatalog.current
    val lang = LocalUiLanguage.current
    return SyncTexts(
        text = { key, vars -> catalog.text(key, lang, vars) },
        has = catalog::has,
        // Only the refused rows use the texts here; the error banner comes from the view model.
        describe = { it },
    )
}

@Composable
private fun Loading() {
    Row(
        Modifier.testTag("menu_sync_loading"),
        horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Spinner()
        PanelText(vueText("menu_sync_loading"))
    }
}

@Composable
private fun LoadError(
    text: String,
    onRetry: () -> Unit,
) {
    val colors = PiliTheme.colors
    Column(
        Modifier
            .fillMaxWidth()
            .background(colors.bgSurface, RoundedCornerShape(PiliTheme.dimens.radiusSm))
            .padding(PiliTheme.dimens.spaceSm)
            .testTag("menu_sync_load_error"),
        verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm),
    ) {
        Text(vueText("menu_sync_load_failed") + " " + text, style = PiliTheme.typography.body, color = colors.accentDanger)
        ActionButton(vueText("menu_sync_retry"), onRetry, Modifier.heightIn(min = RetryHeight).testTag("menu_sync_retry"))
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Body(
    state: MenuSyncUiState,
    status: CatalogSyncStatus,
    texts: SyncTexts,
    callbacks: MenuSyncCallbacks,
) {
    val colors = PiliTheme.colors
    val sync = state.state
    val tone = toneOf(sync)
    FlowRow(
        horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm),
        verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm),
    ) {
        StatusPill(stateText(sync, status.pending), tone, Modifier.testTag("menu_sync_state"))
        if (sync != SyncState.Ok && sync != SyncState.Pending && status.pending > 0L) {
            StatusPill(
                vueText("menu_sync_state_pending", "count" to status.pending),
                colors.accentWarning,
                Modifier.testTag("menu_sync_pending"),
            )
        }
    }
    Column(Modifier.fillMaxWidth().testTag("menu_sync_last")) {
        InfoRow(vueText("menu_sync_last"), status.lastSyncAt?.let(::dayTime) ?: vueText("menu_sync_never"))
    }
    state.errorText?.let {
        Banner(it, if (sync == SyncState.Auth || sync == SyncState.Error) colors.accentDanger else colors.accentWarning, "menu_sync_error")
    }
    if (status.held > 0L) Banner(vueText("menu_sync_held", "count" to status.held), colors.textPrimary, "menu_sync_held")
    if (status.rejected > 0L) Banner(vueText("menu_sync_rejected", "count" to status.rejected), colors.textPrimary, "menu_sync_rejected")
    if (status.waitingLink > 0L) {
        Banner(vueText("menu_sync_waiting_link", "count" to status.waitingLink), colors.textPrimary, "menu_sync_waiting_link")
    }
    SyncButton(state.syncing, callbacks.onSyncNow)
    if (status.baseline == "done") Publish(status, texts)
    if (status.waitingKeys.isNotEmpty()) WaitingList(status.waitingKeys, texts)
    if (status.refused.isNotEmpty()) RefusedList(status.refused, texts)
}

@Composable
private fun stateText(
    state: SyncState,
    pending: Long,
): String =
    when (state) {
        SyncState.Auth -> vueText("menu_sync_state_auth")
        SyncState.Offline -> vueText("menu_sync_state_offline")
        SyncState.Held -> vueText("menu_sync_state_held")
        SyncState.Error -> vueText("menu_sync_state_error")
        SyncState.First -> vueText("menu_sync_state_first")
        SyncState.Pending -> vueText("menu_sync_state_pending", "count" to pending)
        SyncState.Ok, SyncState.Off -> vueText("menu_sync_state_ok")
    }

/** Green, amber or red, as the other panels' pills. */
@Composable
private fun toneOf(state: SyncState): Color {
    val colors = PiliTheme.colors
    return when (state) {
        SyncState.Auth, SyncState.Error -> colors.accentDanger
        SyncState.Ok -> colors.accentSuccess
        else -> colors.accentWarning
    }
}

@Composable
private fun Banner(
    text: String,
    color: Color,
    tag: String,
) {
    Text(
        text,
        style = PiliTheme.typography.body,
        color = color,
        modifier =
            Modifier
                .fillMaxWidth()
                .background(PiliTheme.colors.bgSurface, RoundedCornerShape(PiliTheme.dimens.radiusSm))
                .padding(PiliTheme.dimens.spaceSm)
                .testTag(tag),
    )
}

@Composable
private fun SyncButton(
    syncing: Boolean,
    onClick: () -> Unit,
) {
    val label = vueText(if (syncing) "menu_sync_running" else "menu_sync_action")
    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (syncing) Spinner()
        ActionButton(
            label,
            onClick,
            Modifier.weight(1f).heightIn(min = SyncButtonHeight).testTag("menu_sync_now"),
            enabled = !syncing,
        )
    }
}

@Composable
private fun Spinner() {
    CircularProgressIndicator(
        modifier = Modifier.size(SpinnerSize),
        color = PiliTheme.colors.textSecondary,
        strokeWidth = SpinnerStroke,
    )
}

@Composable
private fun Publish(
    status: CatalogSyncStatus,
    texts: SyncTexts,
) {
    val colors = PiliTheme.colors
    val p = status.publish
    SectionLabel(vueText("menu_sync_publish_title"))
    Column(Modifier.fillMaxWidth().testTag("menu_sync_publish"), verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceXs)) {
        val tone =
            when (p?.state) {
                "published" -> colors.accentSuccess
                "failed" -> colors.accentDanger
                else -> colors.accentWarning
            }
        StatusPill(publishText(p, texts), tone, Modifier.testTag("menu_sync_publish_state"))
        if (p != null) {
            PanelText(
                vueText("menu_sync_publish_by", "name" to p.requestedBy, "at" to dayTime(p.requestedAt)),
                Modifier.testTag("menu_sync_publish_by"),
            )
        }
    }
}

@Composable
private fun WaitingList(
    list: List<WaitingEntry>,
    texts: SyncTexts,
) {
    SectionLabel(vueText("menu_sync_waiting_keys_title"))
    Column(
        Modifier.fillMaxWidth().testTag("menu_sync_waiting_keys"),
        verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm),
    ) {
        list.forEach { w ->
            RowBox {
                Text(entryName(w.name, w.entity, w.key, texts), style = PiliTheme.typography.body, color = PiliTheme.colors.textPrimary)
                w.message?.let { Text(it, style = PiliTheme.typography.label, color = PiliTheme.colors.textSecondary) }
            }
        }
    }
}

@Composable
private fun RefusedList(
    list: List<RefusedChange>,
    texts: SyncTexts,
) {
    SectionLabel(vueText("menu_sync_refused_title"))
    Column(Modifier.fillMaxWidth().testTag("menu_sync_refused"), verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm)) {
        list.forEachIndexed { index, c -> RefusedRow(index, c, texts) }
    }
}

@Composable
private fun RefusedRow(
    index: Int,
    c: RefusedChange,
    texts: SyncTexts,
) {
    val colors = PiliTheme.colors
    RowBox(Modifier.testTag("menu_sync_refused_$index")) {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm)) {
            Text(
                entryName(c.name, c.entity, c.key, texts),
                style = PiliTheme.typography.body,
                color = colors.textPrimary,
                modifier = Modifier.weight(1f),
            )
            Text(
                vueText(if (c.origin == "pos") "menu_sync_from_pos" else "menu_sync_from_dashboard"),
                style = PiliTheme.typography.label,
                color = colors.textSecondary,
                textAlign = TextAlign.End,
            )
        }
        val value = valueText(c, texts)
        Text(
            fieldLabel(c, texts) + (value?.let { " → $it" } ?: ""),
            style = PiliTheme.typography.label,
            color = colors.textSecondary,
        )
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm)) {
            Text(
                vueText(if (c.outcome == "superseded") "menu_sync_superseded" else "menu_sync_invalid") +
                    (c.reason?.let { " · $it" } ?: ""),
                style = PiliTheme.typography.label,
                color = colors.textSecondary,
                modifier = Modifier.weight(1f),
            )
            c.at?.let {
                Text(
                    dayTime(it),
                    style = PiliTheme.typography.label.copy(fontFamily = PiliTheme.typography.familyFigures),
                    color = colors.textSecondary,
                    modifier = Modifier.testTag("menu_sync_refused_at"),
                )
            }
        }
    }
}

@Composable
private fun RowBox(
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    Column(
        modifier
            .fillMaxWidth()
            .background(PiliTheme.colors.bgSurface, RoundedCornerShape(PiliTheme.dimens.radiusSm))
            .padding(PiliTheme.dimens.spaceSm),
        verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceXs),
    ) { content() }
}
