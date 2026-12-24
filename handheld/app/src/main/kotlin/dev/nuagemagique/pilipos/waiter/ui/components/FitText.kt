package dev.nuagemagique.pilipos.waiter.ui.components

import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.sp

/** The shortest piece of a word on either side of a hyphen. */
private const val PIECE_MIN = 2

private const val VOWELS = "aeiouyàâäéèêëîïôöùûü"

/** Consonants a syllable starts with together. */
private val Pairs = setOf("ch", "ph", "sh", "th", "gn", "bl", "br", "cl", "cr", "dr", "fl", "fr", "gl", "gr", "pl", "pr", "tr", "vr")

/** A text as it fits its place: a smaller size first, then a hyphen, then an ellipsis. */
internal data class Fitted(
    val text: String,
    val size: TextUnit,
)

/**
 * A label in a narrow place. It becomes smaller, down to [minSize], before anything is cut; a word that is too long
 * even so is broken between two syllables, with a hyphen. Not for a parent that asks for intrinsic sizes.
 */
@Composable
fun FitText(
    text: String,
    style: TextStyle,
    color: Color,
    minSize: TextUnit,
    modifier: Modifier = Modifier,
    maxLines: Int = 1,
    textAlign: TextAlign? = null,
) {
    val measurer = rememberTextMeasurer()
    BoxWithConstraints(modifier) {
        val width = constraints.maxWidth
        val fitted = remember(text, style, minSize, maxLines, width) { fit(text, style, minSize, maxLines, width, measurer) }
        Text(
            fitted.text,
            modifier = if (fitted.text == text) Modifier else Modifier.semantics { contentDescription = text },
            style = style.copy(fontSize = fitted.size),
            color = color,
            textAlign = textAlign,
            maxLines = maxLines,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Suppress("LongParameterList")
private fun fit(
    text: String,
    style: TextStyle,
    minSize: TextUnit,
    maxLines: Int,
    width: Int,
    measurer: TextMeasurer,
): Fitted {
    fun widthAt(
        part: String,
        size: TextUnit,
    ) = measurer.measure(part, style.copy(fontSize = size), softWrap = false, maxLines = 1).size.width

    fun allFits(size: TextUnit): Boolean =
        if (maxLines == 1) {
            widthAt(text, size) <= width
        } else {
            wordsOf(text).all { widthAt(it, size) <= width } &&
                !measurer
                    .measure(text, style.copy(fontSize = size), maxLines = maxLines, constraints = Constraints(maxWidth = width))
                    .hasVisualOverflow
        }
    val sizes = generateSequence(style.fontSize) { (it.value - 1).sp }.takeWhile { it.value >= minSize.value }
    val size = sizes.firstOrNull(::allFits) ?: minSize
    if (maxLines == 1 || wordsOf(text).all { widthAt(it, size) <= width }) return Fitted(text, size)
    val broken = text.split(' ').joinToString(" ") { word -> hyphenated(word) { widthAt(it, style.fontSize) <= width } }
    return Fitted(broken, style.fontSize)
}

/** What must not be broken without a hyphen: a word of an alphabet. Chinese breaks between any two characters. */
private fun wordsOf(text: String): List<String> = text.split(' ').filter { word -> word.none { Character.isIdeographic(it.code) } }

/** [word] in pieces that each [fits], a hyphen and a line break between them. */
internal fun hyphenated(
    word: String,
    fits: (String) -> Boolean,
): String {
    val whole = word.length < 2 * PIECE_MIN || word.any { Character.isIdeographic(it.code) } || fits(word)
    val cuts = if (whole) emptyList() else (PIECE_MIN..word.length - PIECE_MIN).filter { fits(word.take(it) + "-") }
    // Between syllables, else wherever it fits.
    val cut = cuts.lastOrNull { startsSyllable(word, it) } ?: cuts.lastOrNull()
    return if (cut == null) word else word.take(cut) + "-\n" + hyphenated(word.drop(cut), fits)
}

/** French syllables: a break before a consonant, or two that belong together, followed by a vowel. */
private fun startsSyllable(
    word: String,
    at: Int,
): Boolean {
    val text = word.lowercase()

    fun vowel(index: Int) = text.getOrNull(index)?.let { it in VOWELS } == true

    fun pair(index: Int) = text.length >= index + 2 && text.substring(index, index + 2) in Pairs
    return when {
        vowel(at) -> false
        pair(at) -> vowel(at + 2)
        else -> vowel(at + 1) && !pair(at - 1)
    }
}
