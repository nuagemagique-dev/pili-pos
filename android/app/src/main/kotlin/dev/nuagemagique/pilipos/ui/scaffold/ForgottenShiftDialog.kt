package dev.nuagemagique.pilipos.ui.scaffold

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.feature.order.PickupTime
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.ui.components.NumPad
import dev.nuagemagique.pilipos.ui.components.PiliButton
import dev.nuagemagique.pilipos.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.ui.components.PiliDialog
import dev.nuagemagique.pilipos.ui.format.PosDateTime
import dev.nuagemagique.pilipos.ui.state.ForgottenShiftPrompt
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.ForgottenShift

private val DialogMaxWidth = 560.dp

/** The texts of a [ShiftHourDialog]. */
internal data class ShiftHourTexts(
    val title: String,
    val question: String,
    val note: String,
    val confirm: String,
    val cancel: String,
)

/** The question of [entry] about a forgotten shift, nothing without one. */
@Composable
internal fun ForgottenShiftHost(
    entry: ScaffoldEntryPoint,
    language: AppLanguage,
) {
    val store = entry.forgottenShift()
    val prompt by store.prompt.collectAsState()
    prompt?.let { ForgottenShiftDialog(it, language, onConfirm = store::close, onLater = store::later) }
}

/**
 * "Fin de service oubliée", after a login: the hour the person left at, then the departure and the arrival are signed.
 * "Plus tard" (and Back) closes it without signing anything; a tap beside it does nothing.
 */
@Composable
internal fun ForgottenShiftDialog(
    prompt: ForgottenShiftPrompt,
    language: AppLanguage,
    onConfirm: (String) -> Unit,
    onLater: () -> Unit,
) {
    BackHandler(onBack = onLater)
    key(prompt.shift.shiftId) {
        ShiftHourDialog(
            texts =
                ShiftHourTexts(
                    title = uiText(R.string.ui_shift_title),
                    question = arrivalText(R.string.ui_shift_question, prompt.shift, language),
                    note = uiText(R.string.ui_shift_note),
                    confirm = uiText(R.string.ui_shift_confirm),
                    cancel = uiText(R.string.ui_shift_later),
                ),
            initial = null,
            busy = prompt.busy,
            error = prompt.error,
            onConfirm = onConfirm,
            onCancel = onLater,
        )
    }
}

/** The text [id] about the arrival of [shift]: `{name}`, `{weekday}`, `{date}` and `{time}`, in Belgian time. */
@Composable
internal fun arrivalText(
    id: Int,
    shift: ForgottenShift,
    language: AppLanguage,
): String {
    val at = shift.startedAt
    return uiText(
        id,
        "name" to shift.name,
        "weekday" to PosDateTime.formatTimestamp(at) { PosDateTime.formatWeekday(it, language.locale) },
        "date" to PosDateTime.formatTimestamp(at, PosDateTime::formatDay),
        "time" to PosDateTime.formatTimestamp(at, PosDateTime::formatTime),
    )
}

/**
 * The hour a shift ended at, typed on the shared pad like a pickup time ("2230" reads 22:30), starting on [initial]
 * ("HH:MM"). The [error] shows under the hour until another one is typed. Test tags: `shift_hour_dialog`, `shift_hour`,
 * `shift_hour_error`, `shift_hour_cancel`, `shift_hour_confirm`, plus the pad keys.
 */
@Composable
@Suppress("LongParameterList") // The state of one dialog and its two answers.
internal fun ShiftHourDialog(
    texts: ShiftHourTexts,
    initial: String?,
    busy: Boolean,
    error: String?,
    onConfirm: (String) -> Unit,
    onCancel: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var digits by rememberSaveable { mutableStateOf(initial.orEmpty().filter { it.isDigit() }) }
    var sent by rememberSaveable { mutableStateOf<String?>(null) }
    val time = PickupTime.value(digits)
    val c = PiliTheme.colors
    val t = PiliTheme.typography
    Box(modifier = modifier.fillMaxSize().testTag("shift_hour_dialog")) {
        PiliDialog(
            title = texts.title,
            onDismissRequest = null,
            maxWidth = DialogMaxWidth,
            actions = {
                PiliButton(
                    text = texts.cancel,
                    onClick = onCancel,
                    enabled = !busy,
                    variant = PiliButtonVariant.Secondary,
                    modifier = Modifier.testTag("shift_hour_cancel"),
                )
                PiliButton(
                    text = texts.confirm,
                    onClick = {
                        sent = digits
                        time?.let(onConfirm)
                    },
                    enabled = time != null && !busy,
                    modifier = Modifier.testTag("shift_hour_confirm"),
                )
            },
        ) {
            Column(
                modifier = Modifier.fillMaxWidth(),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceMd),
            ) {
                Text(texts.question, style = t.body.copy(fontSize = t.sizeLg), color = c.textPrimary, modifier = Modifier.fillMaxWidth())
                Text(
                    text = PickupTime.display(digits),
                    style = t.figure.copy(fontSize = t.sizeXl),
                    color = c.accentPrimary,
                    modifier = Modifier.testTag("shift_hour"),
                )
                if (error != null && digits == sent) HourError(error)
                NumPad(
                    onKey = { key -> if (!busy) digits = PickupTime.press(digits, key) },
                    clearLabel = uiText(R.string.ui_common_numpad_clear),
                    backspaceLabel = uiText(R.string.ui_common_numpad_backspace),
                )
                Text(texts.note, style = t.body, color = c.textSecondary, modifier = Modifier.fillMaxWidth())
            }
        }
    }
}

/** Why the hour, or the signature, was refused; read aloud as soon as it shows. */
@Composable
private fun HourError(error: String) {
    Text(
        text = error,
        style = PiliTheme.typography.body,
        color = PiliTheme.colors.accentDanger,
        textAlign = TextAlign.Center,
        modifier = Modifier.testTag("shift_hour_error").semantics { liveRegion = LiveRegionMode.Polite },
    )
}
