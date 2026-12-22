package dev.nuagemagique.pilipos.feature.order

import uniffi.pos_ffi.MenuItem
import java.text.Normalizer

// ── Search by name on the code pad (UX study 2026-12-22; Android only so far) ──

/** Longest name the pad takes. */
internal const val NAME_SEARCH_MAX = 24

/** The blank between two words, as the space key gives it. */
internal const val NAME_BLANK = " "

/** The letter keys of the name search. */
internal val NameLetters: List<String> = ('A'..'Z').map { it.toString() }

private val Marks = Regex("\\p{M}")
private val NotWord = Regex("[^\\p{L}\\p{N}]+")
private val NameKey = Regex("^[A-Za-z0-9]$")

/** A name as it is compared: no accents, lower case, words split by one blank. */
internal fun foldName(name: String): String =
    Normalizer
        .normalize(name.replace("œ", "oe").replace("Œ", "oe"), Normalizer.Form.NFD)
        .replace(Marks, "")
        .lowercase()
        .replace(NotWord, NAME_BLANK)
        .trim()

/** The text after one key: a letter, a digit or a blank; a blank first or after another is ignored. */
internal fun typeNameKey(
    text: String,
    key: String,
): String =
    when {
        text.length >= NAME_SEARCH_MAX -> text
        key == NAME_BLANK -> if (text.isEmpty() || text.endsWith(NAME_BLANK)) text else text + NAME_BLANK
        NameKey.matches(key) -> text + key.uppercase()
        else -> text
    }

/**
 * The products with a word that starts with each typed word, the names that start with the whole text first, else in
 * the order of the menu. The French name is found too when the grid shows another language: the pad has Latin letters.
 */
internal fun searchByName(
    items: List<MenuItem>,
    text: String,
): List<MenuItem> {
    val wanted = foldName(text)
    if (wanted.isEmpty()) return emptyList()
    val words = wanted.split(NAME_BLANK)
    val (leads, others) =
        items
            .map { it to listOf(foldName(it.name), foldName(it.nameFr.orEmpty())) }
            .filter { (_, names) ->
                val parts = names.flatMap { it.split(NAME_BLANK) }
                words.all { w -> parts.any { it.startsWith(w) } }
            }.partition { (_, names) -> names.any { it.startsWith(wanted) } }
    return (leads + others).map { it.first }
}
