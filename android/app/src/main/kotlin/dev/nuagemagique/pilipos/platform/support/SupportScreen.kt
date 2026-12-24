package dev.nuagemagique.pilipos.platform.support

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.platform.PlatformBackButton
import dev.nuagemagique.pilipos.ui.components.PiliButton
import dev.nuagemagique.pilipos.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.ui.components.PinDialog
import dev.nuagemagique.pilipos.ui.components.PinMode
import dev.nuagemagique.pilipos.ui.components.PinPadTexts
import dev.nuagemagique.pilipos.ui.di.rememberEntryPoint
import dev.nuagemagique.pilipos.ui.format.PosDateTime
import dev.nuagemagique.pilipos.ui.text.PosUiRoot
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme

/** What the operator can do on the remote support screen. */
internal data class SupportCallbacks(
    val onBack: () -> Unit = {},
    val onStart: () -> Unit = {},
    val onShow: () -> Unit = {},
    val onStop: () -> Unit = {},
    val onPin: suspend (String) -> Unit = {},
    val onPinClose: () -> Unit = {},
    val describeError: (Throwable) -> String = { it.message.orEmpty() },
)

/** The remote support screen (route `platform/support`, managers). */
@Composable
internal fun SupportScreen(
    onBack: () -> Unit = {},
    graph: SupportEntryPoint = rememberEntryPoint<SupportEntryPoint>(),
) {
    val model =
        viewModel {
            SupportViewModel(graph.remoteSupport()) {
                graph
                    .session()
                    .currentUser.value
                    ?.insz
            }
        }
    val state by model.state.collectAsStateWithLifecycle()
    PosUiRoot {
        SupportContent(
            state,
            SupportCallbacks(
                onBack = onBack,
                onStart = model::ask,
                onShow = model::show,
                onStop = model::stop,
                onPin = model::submitPin,
                onPinClose = model::closePin,
                describeError = { graph.errors().text(it, graph.settings().language.value) },
            ),
        )
    }
}

/**
 * The stateless body of [SupportScreen]. Test tags: `support_root`, `support_back`, `support_start`, `support_show`,
 * `support_stop`, `support_unavailable`, `support_problem`, `support_running`, `support_view_only`, `support_pin_dialog`.
 */
@Composable
internal fun SupportContent(
    state: SupportUiState,
    callbacks: SupportCallbacks,
) {
    val colors = PiliTheme.colors
    val dimens = PiliTheme.dimens
    Box(modifier = Modifier.fillMaxSize().background(colors.bgPrimary).testTag("support_root")) {
        Column(
            modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(dimens.spaceLg),
            verticalArrangement = Arrangement.spacedBy(dimens.spaceMd),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(dimens.spaceMd)) {
                PlatformBackButton(onBack = callbacks.onBack, tag = "support_back")
                Text(vueText("support_title"), style = PiliTheme.typography.title, color = colors.textPrimary)
            }
            Paragraph(uiText(R.string.plat_support_steps))
            Paragraph(uiText(R.string.plat_support_privacy))
            state.problem?.let { Warning(uiText(it), "support_problem") }
            val session = state.session
            when {
                session != null -> Running(session, callbacks)
                state.available == false -> Warning(uiText(R.string.plat_support_unavailable), "support_unavailable")
                else ->
                    PiliButton(
                        text = vueText("support_start"),
                        onClick = callbacks.onStart,
                        enabled = state.available == true,
                        modifier = Modifier.testTag("support_start"),
                    )
            }
        }
        if (state.askingPin) SupportPinDialog(callbacks)
    }
}

@Composable
private fun Running(
    session: SupportSession,
    callbacks: SupportCallbacks,
) {
    val since = session.startedAt?.let(PosDateTime::parseTimestamp)?.let(PosDateTime::formatDayTime)
    Text(
        vueText("support_running_since", "time" to (since ?: "?"), "name" to (session.startedBy ?: "?")),
        style = PiliTheme.typography.body,
        color = PiliTheme.colors.textPrimary,
        modifier = Modifier.testTag("support_running"),
    )
    if (!session.canControl) Warning(uiText(R.string.plat_support_view_only), "support_view_only")
    Row(horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceMd)) {
        PiliButton(
            text = uiText(R.string.plat_support_show),
            onClick = callbacks.onShow,
            modifier = Modifier.testTag("support_show"),
        )
        PiliButton(
            text = vueText("support_stop"),
            onClick = callbacks.onStop,
            variant = PiliButtonVariant.Danger,
            modifier = Modifier.testTag("support_stop"),
        )
    }
}

@Composable
private fun Paragraph(text: String) {
    Text(text, style = PiliTheme.typography.body, color = PiliTheme.colors.textSecondary)
}

@Composable
private fun Warning(
    text: String,
    tag: String,
) {
    Text(text, style = PiliTheme.typography.body, color = PiliTheme.colors.accentWarning, modifier = Modifier.testTag(tag))
}

@Composable
private fun SupportPinDialog(callbacks: SupportCallbacks) {
    PinDialog(
        mode = PinMode.Verify,
        texts =
            PinPadTexts(
                title = vueText("pin_enter"),
                hint = vueText("pin_confirm_manager"),
                enterPrompt = vueText("pin_enter"),
                confirmPrompt = vueText("pin_confirm"),
                mismatch = vueText("pin_mismatch"),
                cancel = vueText("back"),
                clearLabel = uiText(R.string.ui_common_numpad_clear),
                backspaceLabel = uiText(R.string.ui_common_numpad_backspace),
            ),
        onSubmit = callbacks.onPin,
        describeError = callbacks.describeError,
        onDone = callbacks.onPinClose,
        onCancel = callbacks.onPinClose,
        modifier = Modifier.testTag("support_pin_dialog"),
    )
}
