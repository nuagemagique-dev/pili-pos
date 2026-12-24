package dev.nuagemagique.pilipos.waiter.feature.menu

import java.nio.charset.Charset
import java.nio.charset.CharsetEncoder

/** The longest note the till takes. */
const val NOTE_MAX: Int = 60

private const val SEPARATOR = ", "

/** What the kitchen printer can print: code page 858. */
private val printable: CharsetEncoder = Charset.forName("IBM00858").newEncoder()

/** [text] without what the kitchen printer cannot print, and whether something was left out. */
internal fun printableNote(text: String): Pair<String, Boolean> {
    val kept = text.filter { it >= ' ' && printable.canEncode(it) }
    return kept.take(NOTE_MAX) to (kept != text)
}

/** The parts of [note]: the quick notes and what was typed. */
private fun partsOf(note: String): List<String> = note.split(",").map { it.trim() }.filter { it.isNotEmpty() }

/** True when the quick note [quick] is in [note]. */
internal fun hasQuickNote(
    note: String,
    quick: String,
): Boolean = partsOf(note).any { it.equals(quick, ignoreCase = true) }

/** [note] with the quick note [quick] added, or taken away when it was there. Unchanged when it would be too long. */
internal fun toggleQuickNote(
    note: String,
    quick: String,
): String {
    val parts = partsOf(note)
    val next = if (hasQuickNote(note, quick)) parts.filterNot { it.equals(quick, ignoreCase = true) } else parts + quick
    return next.joinToString(SEPARATOR).takeIf { it.length <= NOTE_MAX } ?: note
}
