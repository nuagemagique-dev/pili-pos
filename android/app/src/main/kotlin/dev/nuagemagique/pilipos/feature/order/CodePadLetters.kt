package dev.nuagemagique.pilipos.feature.order

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.intl.LocaleList
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.Hyphens
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.ui.components.tapScale
import dev.nuagemagique.pilipos.ui.format.bilingualCategoryName
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.Category
import kotlin.math.floor

/** Up to this many letters the keys carry the names of the categories, three a row; more letters keep plain keys. */
private const val NAMED_LETTERS_MAX = 12
private const val NAMED_COLUMNS = 3

/** The height of a key with a name: what the screen leaves, never less than the letter and two lines of the name need. */
private val NamedKeyMin = 76.dp
private val NamedKeyMax = 92.dp

private val KeyStripe = 5.dp
private val KeyNamePadding = 3.dp
private val KeyLetterLine = 28.sp
private val KeyNameLine = 20.sp
private const val NAME_LINES = 2

/** A last word this short ("de", "et", "aux") does not end a shortened name. */
private const val LINK_WORD = 3

/** How far a letter key goes from Ardoise towards Brume, at rest and pressed: a shade lighter than the digits. */
internal const val LETTER_TINT = 0.12f
internal const val LETTER_TINT_PRESSED = 0.24f

/**
 * The height of the letter keys that carry a category name in [room], or null when the keys stay plain: more than
 * [NAMED_LETTERS_MAX] letters, or a screen too low for the letter and two lines of 18 sp.
 */
internal fun namedKeyHeight(
    letters: Int,
    room: Dp,
    gap: Dp,
): Dp? {
    if (letters !in 1..NAMED_LETTERS_MAX) return null
    val rows = (letters + NAMED_COLUMNS - 1) / NAMED_COLUMNS
    // Whole dp, so that the rounding of four rows never pushes the last one under the edge.
    val height = floor(((room - gap * (rows - 1)) / rows).value).dp
    return if (height < NamedKeyMin) null else minOf(height, NamedKeyMax)
}

/**
 * The letters the menu codes use, right above the digits (they alone scroll), or that no product has a code. With
 * [named] (the height of a key) each key carries its category; else the plain keys, on more columns past twelve letters.
 */
@Composable
internal fun ColumnScope.CodeLetters(
    pad: CodePadState,
    categories: List<Category>,
    language: AppLanguage,
    named: Dp?,
    actions: CodePadActions,
) {
    if (pad.noCodes) {
        Text(
            text = uiText(R.string.ui_order_code_none),
            style = PiliTheme.typography.body.copy(fontWeight = PiliTheme.typography.weightBold),
            color = PiliTheme.colors.accentWarning,
            modifier = Modifier.testTag("code_pad_no_codes"),
        )
    }
    val byLetter = remember(pad.items, categories) { letterCategories(pad.items, categories) }
    Column(
        modifier = Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm, Alignment.Bottom),
    ) {
        val columns = if (named != null) NAMED_COLUMNS else letterColumns(pad.letters.size)
        pad.letters.chunked(columns).forEach { row ->
            KeyRow(Modifier.fillMaxWidth()) {
                row.forEach { letter ->
                    if (named != null) {
                        LetterKey(letter, byLetter[letter], language, letter == pad.typedLetter, named) { actions.onKey(letter) }
                    } else {
                        PadKey(letter, "code_key_$letter", height = KeyHeight, letter = true) { actions.onKey(letter) }
                    }
                }
                repeat(columns - row.size) { Box(Modifier.weight(1f)) }
            }
        }
    }
}

/**
 * A letter with the name of its [category] under it and the colour of the category on top; the key of the typed code
 * takes the selection colours. A letter that starts no code has no name. Test tags: `code_key_<letter>`,
 * `code_key_<letter>_name`.
 */
@Composable
private fun RowScope.LetterKey(
    letter: String,
    category: Category?,
    language: AppLanguage,
    chosen: Boolean,
    height: Dp,
    onClick: () -> Unit,
) {
    val c = PiliTheme.colors
    val t = PiliTheme.typography
    val source = remember { MutableInteractionSource() }
    val pressed by source.collectIsPressedAsState()
    val face = if (chosen) c.selectedBg else lerp(c.bgSurface, c.textPrimary, if (pressed) LETTER_TINT_PRESSED else LETTER_TINT)
    val ink = if (chosen) c.selectedFg else c.textPrimary
    Box(
        modifier =
            Modifier
                .weight(1f)
                .height(height)
                .tapScale(source)
                .clip(RoundedCornerShape(PiliTheme.dimens.radiusMd))
                .background(face)
                .clickable(interactionSource = source, indication = null, role = Role.Button, onClick = onClick)
                .semantics { selected = chosen }
                .testTag("code_key_$letter"),
    ) {
        if (category != null) Box(Modifier.fillMaxWidth().height(KeyStripe).background(parseCategoryColor(category.color) ?: c.border))
        Column(
            modifier =
                Modifier
                    .align(Alignment.Center)
                    .fillMaxWidth()
                    .padding(top = KeyStripe, start = KeyNamePadding, end = KeyNamePadding),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text(letter, style = t.body.copy(fontSize = t.sizeCode, lineHeight = KeyLetterLine, fontWeight = t.weightBold), color = ink)
            category?.let {
                KeyName(
                    name = bilingualCategoryName(it.name, it.nameFr, it.nameZh, language).primary,
                    style = t.body.copy(fontSize = t.sizeXs, lineHeight = KeyNameLine, fontWeight = t.weightBold, color = ink),
                    tag = "code_key_${letter}_name",
                )
            }
        }
    }
}

/**
 * A category name on a key: whole on two lines when it fits, else its first words that do ("Assortiments de makis" reads
 * "Assortiments"). It is never written smaller.
 */
@Composable
private fun KeyName(
    name: String,
    style: TextStyle,
    tag: String,
) {
    val measurer = rememberTextMeasurer()
    // A single long word ("Accompagnement") is cut with a hyphen, by the rules of the language of the names.
    val hyphens = if (name.trim().contains(' ')) Hyphens.None else Hyphens.Auto
    val text = style.copy(localeList = LocaleList("fr"), hyphens = hyphens, textAlign = TextAlign.Center)
    BoxWithConstraints(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
        val room = Constraints(maxWidth = constraints.maxWidth)
        val shown =
            remember(name, room, text) {
                shortenedName(name) { candidate ->
                    val widest = candidate.split(' ').maxOf { measurer.measure(it, text, maxLines = 1, softWrap = false).size.width }
                    val fits = !measurer.measure(candidate, text, maxLines = NAME_LINES, constraints = room).hasVisualOverflow
                    fits && (hyphens == Hyphens.Auto || widest <= room.maxWidth)
                }
            }
        Text(shown, style = text, maxLines = NAME_LINES, overflow = TextOverflow.Ellipsis, modifier = Modifier.testTag(tag))
    }
}

/** [name] when it [fits], else as many of its first words as fit; its first word when even that one does not. */
internal fun shortenedName(
    name: String,
    fits: (String) -> Boolean,
): String {
    val words = name.trim().split(Regex("\\s+"))
    return (words.size downTo 1)
        .asSequence()
        .filter { it == words.size || it == 1 || words[it - 1].length > LINK_WORD }
        .map { words.take(it).joinToString(" ") }
        .firstOrNull(fits) ?: words.first()
}
