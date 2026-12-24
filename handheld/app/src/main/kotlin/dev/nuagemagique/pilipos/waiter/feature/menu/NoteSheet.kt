package dev.nuagemagique.pilipos.waiter.feature.menu

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.core.DraftLine
import dev.nuagemagique.pilipos.waiter.core.Names
import dev.nuagemagique.pilipos.waiter.i18n.shown
import dev.nuagemagique.pilipos.waiter.i18n.txt
import dev.nuagemagique.pilipos.waiter.ui.components.MainButton
import dev.nuagemagique.pilipos.waiter.ui.components.Sheet
import dev.nuagemagique.pilipos.waiter.ui.components.SheetTitle
import dev.nuagemagique.pilipos.waiter.ui.components.SideButton
import dev.nuagemagique.pilipos.waiter.ui.components.SmallButtonHeight
import dev.nuagemagique.pilipos.waiter.ui.components.TextEntry
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme

/** The kitchen note of a draft line (M4): chips first, the keyboard only after a tap in the field. */
@Composable
fun NoteSheet(
    line: DraftLine,
    quickNotes: List<Names>,
    onSave: (String?) -> Unit,
    onDismiss: () -> Unit,
) {
    var note by rememberSaveable(line.key) { mutableStateOf(line.note.orEmpty()) }
    var refused by rememberSaveable(line.key) { mutableStateOf(false) }
    val title = txt(R.string.hh_note_title)
    Sheet(
        title = title,
        onDismiss = onDismiss,
        footer = {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                SideButton(txt(R.string.hh_back), onDismiss, Modifier.weight(1f), tall = true)
                MainButton(
                    txt(R.string.hh_note_save),
                    { onSave(note.trim().ifEmpty { null }) },
                    Modifier.weight(1f).testTag("note_save"),
                )
            }
        },
    ) {
        SheetTitle(title, "${line.quantity}× ${listOfNotNull(line.names.shown(), line.code).joinToString(" · ")}")
        Column(
            Modifier.verticalScroll(rememberScrollState()).padding(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            QuickNotes(quickNotes, note) { note = toggleQuickNote(note, it) }
            TextEntry(
                value = note,
                onValue = { typed ->
                    val (kept, dropped) = printableNote(typed)
                    note = kept
                    refused = dropped
                },
                hint = txt(R.string.hh_note_placeholder),
                modifier = Modifier.testTag("note_field"),
            )
            NoteRules(note.length, refused)
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun QuickNotes(
    quickNotes: List<Names>,
    note: String,
    onToggle: (String) -> Unit,
) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        // The text of the till is what the kitchen reads, whatever the language of the chip.
        quickNotes.forEach { quick -> Chip(quick.shown(), hasQuickNote(note, quick.name)) { onToggle(quick.name) } }
    }
}

@Composable
private fun Chip(
    text: String,
    chosen: Boolean,
    onClick: () -> Unit,
) {
    val colors = PiliTheme.colors
    Box(
        Modifier
            .height(SmallButtonHeight)
            .background(if (chosen) colors.selectedBg else colors.bgSurface, RoundedCornerShape(PiliTheme.dimens.radiusMd))
            .clickable(role = Role.Checkbox, onClick = onClick)
            .semantics { selected = chosen }
            .padding(horizontal = 14.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(text, style = PiliTheme.typography.label, color = if (chosen) colors.selectedFg else colors.textPrimary)
    }
}

@Composable
private fun NoteRules(
    length: Int,
    refused: Boolean,
) {
    val type = PiliTheme.typography
    val colors = PiliTheme.colors
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(
            txt(R.string.hh_note_latin),
            modifier = Modifier.weight(1f),
            style = type.body.copy(fontSize = 14.sp, lineHeight = 19.sp, fontWeight = if (refused) type.weightBold else type.weightNormal),
            color = if (refused) colors.accentWarning else colors.textSecondary,
        )
        Text(
            txt(R.string.hh_note_counter, length.toString()),
            style = type.figure.copy(fontSize = 14.sp, lineHeight = 19.sp),
            color = colors.textSecondary,
        )
    }
}
