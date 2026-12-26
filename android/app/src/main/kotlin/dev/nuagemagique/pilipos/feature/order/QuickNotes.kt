package dev.nuagemagique.pilipos.feature.order

import androidx.compose.runtime.Composable
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.ui.text.uiText

/** The most chips the list holds (`QUICK_NOTES_MAX` of `utils/quickNotes.ts`, `MAX_QUICK_NOTES` of the engine). */
internal const val QUICK_NOTES_MAX: Int = 24

/** How many quick notes are one tap away under the selected cart line; the others are in the note dialog. */
internal const val LINE_QUICK_NOTES: Int = 5

private const val SEPARATOR = ", "

/** The usual notes a new installation comes with (`DEFAULT_QUICK_NOTES` of the engine), lower case. */
private val UsualNotes: Map<String, Int> =
    mapOf(
        "sans wasabi" to R.string.ui_order_quick_no_wasabi,
        "sans sésame" to R.string.ui_order_quick_no_sesame,
        "sans sauce" to R.string.ui_order_quick_no_sauce,
        "sauce à part" to R.string.ui_order_quick_sauce_aside,
        "bien cuit" to R.string.ui_order_quick_well_done,
        "épicé" to R.string.ui_order_quick_spicy,
        "pas épicé" to R.string.ui_order_quick_not_spicy,
        "sans oignon" to R.string.ui_order_quick_no_onion,
        "à emporter" to R.string.ui_order_quick_takeaway,
    )

/** How the chip of [note] reads: a usual note in the language of the operator, one a manager wrote as it is. */
@Composable
internal fun quickNoteLabel(note: String): String = UsualNotes[note.trim().lowercase()]?.let { uiText(it) } ?: note

/** The parts of a note, trimmed, empty ones dropped ("sans wasabi, bien cuit"). */
private fun noteParts(note: String): List<String> = note.split(',').map { it.trim() }.filter { it.isNotEmpty() }

/** Whether [chip] is already one of the parts of [note] (ignoring case). */
internal fun noteHasChip(
    note: String,
    chip: String,
): Boolean {
    val joined = (SEPARATOR + noteParts(note).joinToString(SEPARATOR) + SEPARATOR).lowercase()
    return joined.contains((SEPARATOR + chip.trim() + SEPARATOR).lowercase())
}

/**
 * The note after a tap on [chip] (`appendQuickNote` of `utils/quickNotes.ts`): the chip alone on an empty note, else
 * the note, a comma and the chip. Null when the tap changes nothing: the chip is already in the note, or the result
 * would pass [max].
 */
internal fun appendQuickNote(
    note: String,
    chip: String,
    max: Int = NOTE_MAX,
): String? {
    val text = chip.trim()
    if (text.isEmpty() || noteHasChip(note, text)) return null
    val base = noteParts(note).joinToString(SEPARATOR)
    val next = if (base.isEmpty()) text else base + SEPARATOR + text
    return if (next.length > max) null else next
}

/** The note after a second tap on [chip]: the note without it (ignoring case), the other parts as they were. */
internal fun withoutQuickNote(
    note: String,
    chip: String,
): String {
    val parts = noteParts(note)
    val gone = noteParts(chip)
    val at = parts.windowed(gone.size.coerceAtLeast(1)).indexOfFirst { it.joinToString().equals(gone.joinToString(), ignoreCase = true) }
    return if (at < 0) note else (parts.take(at) + parts.drop(at + gone.size)).joinToString(SEPARATOR)
}

/** The note after a tap on [chip] under the cart line: added, or taken off when it is there. Null when it does not fit. */
internal fun toggledQuickNote(
    note: String,
    chip: String,
): String? = if (noteHasChip(note, chip)) withoutQuickNote(note, chip) else appendQuickNote(note, chip)

/** [list] with the item at [index] moved by [delta] places (clamped); the same list when nothing moves. */
internal fun moveQuickNote(
    list: List<String>,
    index: Int,
    delta: Int,
): List<String> {
    val to = (index + delta).coerceIn(0, maxOf(list.lastIndex, 0))
    if (index !in list.indices || to == index) return list
    return list.toMutableList().also { it.add(to, it.removeAt(index)) }
}

/** [list] with the item at [index] removed. */
internal fun removeQuickNote(
    list: List<String>,
    index: Int,
): List<String> = list.filterIndexed { i, _ -> i != index }

/**
 * [list] with [text] added at the end, trimmed (`addQuickNote` of `utils/quickNotes.ts`). Null when it is blank, too
 * long, already there (ignoring case) or the list is full.
 */
internal fun addQuickNote(
    list: List<String>,
    text: String,
    maxCount: Int = QUICK_NOTES_MAX,
): List<String>? {
    val note = text.trim()
    val refused = note.isEmpty() || note.length > NOTE_MAX || list.size >= maxCount || list.any { it.equals(note, ignoreCase = true) }
    return if (refused) null else list + note
}
