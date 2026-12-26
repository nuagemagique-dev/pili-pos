package dev.nuagemagique.pilipos.feature.settings.forgotten

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.feature.settings.Hairline
import dev.nuagemagique.pilipos.feature.settings.Panel
import dev.nuagemagique.pilipos.feature.settings.PanelText
import dev.nuagemagique.pilipos.feature.settings.PanelTitle
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.ui.format.PosDateTime
import dev.nuagemagique.pilipos.ui.scaffold.ShiftHourDialog
import dev.nuagemagique.pilipos.ui.scaffold.ShiftHourTexts
import dev.nuagemagique.pilipos.ui.scaffold.arrivalText
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.ForgottenShift

private val RowMinHeight = 72.dp

/** The hour given for a shift ("HH:MM"), or null. */
internal fun leftAtHour(shift: ForgottenShift): String? = shift.leftAt?.let { PosDateTime.formatTimestamp(it, PosDateTime::formatTime) }

/**
 * The panel "Départs oubliés": a line per shift that ran over the end of its day, a tap opens the pad of its hour. Without
 * any, one quiet line. Test tags: `forgotten_shifts_section`, `forgotten_shifts_none`, `forgotten_shifts_error`,
 * `forgotten_shift_<id>`, `forgotten_shift_<id>_hour`.
 */
@Composable
internal fun ForgottenShiftsSection(
    state: ForgottenShiftsUiState,
    onEdit: (ForgottenShift) -> Unit,
    modifier: Modifier = Modifier,
) {
    Panel(modifier = modifier.testTag("forgotten_shifts_section")) {
        PanelTitle(uiText(R.string.ui_shift_list_title))
        val shifts = state.shifts
        if (shifts?.isEmpty() == true) {
            PanelText(uiText(R.string.ui_shift_list_none), Modifier.testTag("forgotten_shifts_none"))
        } else if (shifts != null) {
            PanelText(uiText(R.string.ui_shift_list_note))
            Column(Modifier.fillMaxWidth()) {
                shifts.forEach { shift -> key(shift.shiftId) { ShiftRow(shift, onEdit) } }
            }
        }
        state.error?.let {
            PanelText(it, Modifier.testTag("forgotten_shifts_error"), color = PiliTheme.colors.accentDanger)
        }
    }
}

@Composable
private fun ShiftRow(
    shift: ForgottenShift,
    onEdit: (ForgottenShift) -> Unit,
) {
    val c = PiliTheme.colors
    val t = PiliTheme.typography
    val tag = "forgotten_shift_" + shift.shiftId
    val hour = leftAtHour(shift)
    val signed = shift.endedAt?.let { uiText(R.string.ui_shift_signed, "at" to dayTime(it)) } ?: uiText(R.string.ui_shift_open)
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = RowMinHeight)
            .clickable(role = Role.Button) { onEdit(shift) }
            .testTag(tag)
            .padding(vertical = PiliTheme.dimens.spaceSm),
        horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceMd),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(
                shift.name,
                style = t.body.copy(fontSize = t.sizeLg, fontWeight = t.weightBold),
                color = c.textPrimary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                uiText(R.string.ui_shift_arrived, "at" to dayTime(shift.startedAt)) + " · " + signed,
                style = t.body,
                color = c.textSecondary,
            )
        }
        Text(
            hour ?: uiText(R.string.ui_shift_missing),
            style = if (hour != null) t.figure.copy(fontSize = t.sizeLg) else t.body.copy(fontWeight = t.weightBold),
            color = if (hour != null) c.textPrimary else c.accentWarning,
            modifier = Modifier.testTag(tag + "_hour"),
        )
    }
    Hairline()
}

private fun dayTime(at: String): String = PosDateTime.formatTimestamp(at, PosDateTime::formatDayTime)

/** The pad of the hour of [edit], on the hour already given when there is one. */
@Composable
internal fun ShiftHourEditDialog(
    edit: ShiftHourEdit,
    language: AppLanguage,
    onConfirm: (String) -> Unit,
    onCancel: () -> Unit,
) {
    key(edit.shift.shiftId) {
        ShiftHourDialog(
            texts =
                ShiftHourTexts(
                    title = uiText(R.string.ui_shift_edit_title),
                    question = arrivalText(R.string.ui_shift_edit_question, edit.shift, language),
                    note = uiText(R.string.ui_shift_edit_note),
                    confirm = vueText("validate"),
                    cancel = vueText("back"),
                ),
            initial = leftAtHour(edit.shift),
            busy = edit.busy,
            error = edit.error,
            onConfirm = onConfirm,
            onCancel = onCancel,
        )
    }
}
