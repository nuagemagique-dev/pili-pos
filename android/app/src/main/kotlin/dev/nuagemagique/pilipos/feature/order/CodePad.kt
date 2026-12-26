package dev.nuagemagique.pilipos.feature.order

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.ui.components.tapScale
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.Category

/** Width of the pad, a narrow column on the left edge of the order screen. */
internal val CodePadWidth = 360.dp

internal val CodeFieldHeight = 64.dp
internal val KeyHeight = 64.dp

private val OkHeight = 72.dp

/** "Chercher par nom" is twice as wide as "Fermer". */
private const val SEARCH_WEIGHT = 2f

/** The alphabet of the name search: four letters a row, "Y", "Z", the space and backspace on the last one. */
private const val NAMES_PER_ROW = 4

private val PadPadding = 12.dp

/** The digits and the row of "0", and how many gaps part the pieces of the pad. */
private const val DIGIT_ROWS = 4
private const val GAPS = 6
private val DigitRows = listOf(listOf("7", "8", "9"), listOf("4", "5", "6"), listOf("1", "2", "3"))

/** What the pad can ask for. */
internal data class CodePadActions(
    val onKey: (String) -> Unit = {},
    val onBackspace: () -> Unit = {},
    val onClear: () -> Unit = {},
    val onSubmit: () -> Unit = {},
    /** To the search by name, and back to the codes. */
    val onNameMode: () -> Unit = {},
    /** "Fermer": the tabs come back in the middle of the screen. */
    val onClose: () -> Unit = {},
)

/**
 * The pad of the order entry by menu code, a narrow column on the left edge of the order screen (owner request
 * 2026-12-22): the field (the code, the quantity as a pill, a clear button), the line telling what OK will do, the
 * letters the menu codes use, the digits under them and OK at the bottom, the order a code is typed in. The letters carry
 * the names and colours of the categories, in place of the tabs (owner's choice, 2026-12-26, [CodeLetters]). Only the
 * letters scroll when the screen is short: the digits and OK never leave it. The grid shows the products whose code starts
 * with the typed text. "Chercher par nom" (`code_pad_mode`) turns the same column into a search by name: the whole alphabet
 * instead of the letters and digits, OK at the same place. A physical keyboard types into the pad while it has the focus
 * (taken when it opens). "Fermer" (`code_pad_toggle`) closes it. The Linux till still draws the pad of
 * `CodePad.vue` (`docs/android/DECISIONS.md`).
 * Test tags: `code_pad`, `code_pad_display`, `code_pad_qty`, `code_pad_message`, `code_key_<digit|letter>`,
 * `code_key_times`, `code_key_clear`, `code_key_back`, `code_key_ok`.
 */
@Composable
internal fun CodePad(
    pad: CodePadState,
    actions: CodePadActions,
    modifier: Modifier = Modifier,
    categories: List<Category> = emptyList(),
    language: AppLanguage = AppLanguage.FR,
) {
    val c = PiliTheme.colors
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
    BoxWithConstraints(
        modifier =
            modifier
                .width(CodePadWidth)
                .fillMaxHeight()
                .background(c.bgPrimary)
                .drawBehind { drawLine(c.border, Offset(size.width, 0f), Offset(size.width, size.height), strokeWidth = 1.dp.toPx()) }
                .focusRequester(focus)
                .focusable()
                .onKeyEvent { hardwareKey(it, actions) }
                .padding(PadPadding)
                .testTag("code_pad"),
    ) {
        val named = namedKeyHeight(pad.letters.size, lettersRoom(maxHeight, PiliTheme.dimens.spaceSm), PiliTheme.dimens.spaceSm)
        PadColumn(pad, actions, named) { CodeLetters(pad, categories, language, named, actions) }
    }
}

/** The height left for the letters once every other part of the pad and the gaps between them ([gap]) are placed. */
private fun lettersRoom(
    height: Dp,
    gap: Dp,
): Dp {
    val digits = KeyHeight * DIGIT_ROWS + gap * (DIGIT_ROWS - 1)
    val others = CodeFieldHeight + MessageRoom + KeyHeight + digits + OkHeight
    // One gap more: the wider room between the letters and the digits.
    return height - others - gap * (GAPS + 1)
}

/** The parts of the pad from top to bottom, with the [letters] in the middle; the message keeps its room while they are [named]. */
@Composable
private fun PadColumn(
    pad: CodePadState,
    actions: CodePadActions,
    named: Dp?,
    letters: @Composable ColumnScope.() -> Unit,
) {
    val d = PiliTheme.dimens
    val tone = codeTone(pad.message)
    Column(Modifier.fillMaxHeight(), verticalArrangement = Arrangement.spacedBy(d.spaceSm)) {
        CodeField(pad.text, pad.name, tone, actions.onClear)
        CodeMessageLine(pad.message, tone, if (named != null) Modifier.height(MessageRoom) else Modifier)
        ModeKeys(pad.name != null, actions)
        if (pad.name != null) {
            Spacer(Modifier.weight(1f))
            NameKeys(actions)
        } else {
            letters()
            // Letters and digits read as two blocks: the shade of the keys and this gap (owner, 2026-12-22).
            Spacer(Modifier.height(d.spaceSm))
            DigitKeys(actions)
        }
        KeyRow(Modifier.height(OkHeight)) {
            PadKey("OK", "code_key_ok", PiliTheme.colors.textOnAccent, fill = PiliTheme.colors.accentSuccess) { actions.onSubmit() }
        }
    }
}

/** The digits on three columns, 7 8 9 on top; the quantity key, 0 and backspace on the last row. */
@Composable
private fun DigitKeys(actions: CodePadActions) {
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm)) {
        DigitRows.forEach { row -> KeyRow(Modifier.height(KeyHeight)) { row.forEach { k -> CharKey(k, actions) } } }
        KeyRow(Modifier.height(KeyHeight)) {
            PadKey("×", "code_key_times", sub = vueText("code_pad_quantity")) { actions.onKey(TIMES) }
            CharKey("0", actions)
            PadKey("⌫", "code_key_back", PiliTheme.colors.textSecondary, description = vueText("code_pad_backspace")) {
                actions.onBackspace()
            }
        }
    }
}

/** The search by name: the alphabet on four columns, then the space key and backspace. */
@Composable
private fun NameKeys(actions: CodePadActions) {
    val c = PiliTheme.colors
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm)) {
        NameLetters.chunked(NAMES_PER_ROW).forEach { row ->
            KeyRow(Modifier.height(KeyHeight)) {
                row.forEach { l -> PadKey(l, "code_key_$l", letter = true) { actions.onKey(l) } }
                if (row.size < NAMES_PER_ROW) {
                    PadKey(vueText("keyboard_space"), "code_key_space", size = PiliTheme.typography.sizeXs) { actions.onKey(NAME_BLANK) }
                    PadKey("⌫", "code_key_back", c.textSecondary, description = vueText("code_pad_backspace")) { actions.onBackspace() }
                }
            }
        }
    }
}

/** "Chercher par nom" / "Retour aux codes", and "Fermer". */
@Composable
private fun ModeKeys(
    naming: Boolean,
    actions: CodePadActions,
) {
    val size = PiliTheme.typography.sizeMd
    KeyRow(Modifier.height(KeyHeight)) {
        PadKey(
            uiText(if (naming) R.string.ui_order_code_by_code else R.string.ui_order_code_by_name),
            "code_pad_mode",
            weight = SEARCH_WEIGHT,
            size = size,
        ) { actions.onNameMode() }
        PadKey(uiText(R.string.ui_order_code_close), "code_pad_toggle", size = size) { actions.onClose() }
    }
}

@Composable
internal fun KeyRow(
    modifier: Modifier,
    content: @Composable RowScope.() -> Unit,
) {
    Row(modifier, horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm), content = content)
}

@Composable
private fun RowScope.CharKey(
    key: String,
    actions: CodePadActions,
) = PadKey(key, "code_key_$key") { actions.onKey(key) }

@Suppress("LongParameterList")
@Composable
internal fun RowScope.PadKey(
    label: String,
    tag: String,
    color: Color = PiliTheme.colors.textPrimary,
    fill: Color? = null,
    weight: Float = 1f,
    height: Dp? = null,
    letter: Boolean = false,
    size: TextUnit = if (letter) PiliTheme.typography.sizeCode else PiliTheme.typography.sizeXl,
    description: String? = null,
    sub: String? = null,
    onClick: () -> Unit,
) {
    val c = PiliTheme.colors
    val t = PiliTheme.typography
    val source = remember { MutableInteractionSource() }
    val pressed by source.collectIsPressedAsState()
    val face =
        when {
            fill != null -> fill
            letter -> lerp(c.bgSurface, c.textPrimary, if (pressed) LETTER_TINT_PRESSED else LETTER_TINT)
            else -> if (pressed) c.bgPressed else c.bgSurface
        }
    Box(
        modifier =
            Modifier
                .weight(weight)
                .then(if (height != null) Modifier.height(height) else Modifier.fillMaxHeight())
                .tapScale(source)
                .background(face, RoundedCornerShape(PiliTheme.dimens.radiusMd))
                .clickable(interactionSource = source, indication = null, role = Role.Button, onClick = onClick)
                .then(if (description != null) Modifier.semantics { contentDescription = description } else Modifier)
                .testTag(tag),
        contentAlignment = Alignment.Center,
    ) {
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Text(
                text = label,
                style = t.body.copy(fontSize = size, fontWeight = FontWeight.Bold),
                color = color,
                textAlign = TextAlign.Center,
            )
            sub?.let { Text(it, style = t.body.copy(fontSize = t.sizeXs, fontWeight = FontWeight.Bold), color = c.textSecondary) }
        }
    }
}
