package dev.nuagemagique.pilipos.feature.order

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEvent
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.key.utf16CodePoint
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.ui.components.tapScale
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme

/** Width of the pad, a narrow column on the left edge of the order screen. */
internal val CodePadWidth = 360.dp

internal val CodeFieldHeight = 64.dp
private val KeyHeight = 64.dp

private val OkHeight = 72.dp
private val ModeHeight = 56.dp

/** The alphabet of the name search: five letters a row. */
private const val NAMES_PER_ROW = 5

/** "Z", backspace and a wide space key fill the last row of the alphabet. */
private const val SPACE_WEIGHT = 3f

private val PadPadding = 12.dp

/** How far the letter keys go from Ardoise towards Brume, at rest and pressed: a shade lighter than the digits. */
private const val LETTER_TINT = 0.12f
private const val LETTER_TINT_PRESSED = 0.24f
private val DigitRows = listOf(listOf("7", "8", "9"), listOf("4", "5", "6"), listOf("1", "2", "3"))

/** What the pad can ask for. */
internal data class CodePadActions(
    val onKey: (String) -> Unit = {},
    val onBackspace: () -> Unit = {},
    val onClear: () -> Unit = {},
    val onSubmit: () -> Unit = {},
    /** To the search by name, and back to the codes. */
    val onNameMode: () -> Unit = {},
)

/**
 * The pad of the order entry by menu code, a narrow column on the left edge of the order screen (owner request
 * 2026-12-22): the field (the code, the quantity as a pill, a clear button), the line telling what OK will do, the
 * letters the menu codes use, the digits under them and OK at the bottom, the order a code is typed in. Only the letters
 * scroll when the screen is short: the digits and OK never leave it. The grid shows the products whose code starts with
 * the typed text. "Chercher par nom" (`code_pad_mode`) turns the same column into a search by name: the whole alphabet
 * instead of the letters and digits, OK at the same place. A physical keyboard types into the pad while it has the focus
 * (taken when it opens). The Linux till still draws the pad of `CodePad.vue` (`docs/android/DECISIONS.md`).
 * Test tags: `code_pad`, `code_pad_display`, `code_pad_qty`, `code_pad_message`, `code_key_<digit|letter>`,
 * `code_key_times`, `code_key_clear`, `code_key_back`, `code_key_ok`.
 */
@Composable
internal fun CodePad(
    pad: CodePadState,
    actions: CodePadActions,
    modifier: Modifier = Modifier,
) {
    val d = PiliTheme.dimens
    val c = PiliTheme.colors
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
    val tone = codeTone(pad.message)
    Column(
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
        verticalArrangement = Arrangement.spacedBy(d.spaceSm),
    ) {
        CodeField(pad.text, pad.name, tone, actions.onClear)
        CodeMessageLine(pad.message, tone)
        ModeKey(pad.name != null, actions.onNameMode)
        if (pad.name != null) {
            Spacer(Modifier.weight(1f))
            NameKeys(actions)
        } else {
            CodeLetters(pad, actions)
            // Letters and digits read as two blocks: the shade of the keys and this gap (owner, 2026-12-22).
            Spacer(Modifier.height(d.spaceSm))
            DigitKeys(actions)
        }
        KeyRow(Modifier.height(OkHeight)) {
            PadKey("OK", "code_key_ok", c.textOnAccent, fill = c.accentSuccess) { actions.onSubmit() }
        }
    }
}

/** The letters the menu codes use, right above the digits (they alone scroll), or that no product has a code. */
@Composable
private fun ColumnScope.CodeLetters(
    pad: CodePadState,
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
    Column(
        modifier = Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm, Alignment.Bottom),
    ) {
        val columns = letterColumns(pad.letters.size)
        pad.letters.chunked(columns).forEach { row ->
            KeyRow(Modifier.fillMaxWidth()) {
                row.forEach { l -> PadKey(l, "code_key_$l", height = KeyHeight, small = true, letter = true) { actions.onKey(l) } }
                repeat(columns - row.size) { Box(Modifier.weight(1f)) }
            }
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

/** The search by name: the alphabet on five columns, then backspace and the space key. */
@Composable
private fun NameKeys(actions: CodePadActions) {
    val c = PiliTheme.colors
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceSm)) {
        NameLetters.chunked(NAMES_PER_ROW).forEach { row ->
            KeyRow(Modifier.height(KeyHeight)) {
                row.forEach { l -> PadKey(l, "code_key_$l", small = true, letter = true) { actions.onKey(l) } }
                if (row.size < NAMES_PER_ROW) {
                    PadKey("⌫", "code_key_back", c.textSecondary, small = true, description = vueText("code_pad_backspace")) {
                        actions.onBackspace()
                    }
                    PadKey(vueText("keyboard_space"), "code_key_space", weight = SPACE_WEIGHT, small = true) { actions.onKey(NAME_BLANK) }
                }
            }
        }
    }
}

/** "Chercher par nom" / "Retour aux codes". */
@Composable
private fun ModeKey(
    naming: Boolean,
    onClick: () -> Unit,
) {
    KeyRow(Modifier.height(ModeHeight)) {
        PadKey(
            uiText(if (naming) R.string.ui_order_code_by_code else R.string.ui_order_code_by_name),
            "code_pad_mode",
            small = true,
        ) { onClick() }
    }
}

/** A key of a physical keyboard: Enter, Backspace, Escape, a digit, a letter or `*`; true when the pad took it. */
private fun hardwareKey(
    event: KeyEvent,
    actions: CodePadActions,
): Boolean {
    val action: (() -> Unit)? =
        if (event.type != KeyEventType.KeyDown) {
            null
        } else {
            when (event.key) {
                Key.Enter, Key.NumPadEnter -> actions.onSubmit
                Key.Backspace -> actions.onBackspace
                Key.Escape -> actions.onClear
                else -> padChar(event.utf16CodePoint)?.let { key -> { actions.onKey(key) } }
            }
        }
    action?.invoke()
    return action != null
}

private const val ASCII_END = 128

/**
 * The pad key a typed character stands for: an ASCII letter or digit, `*` or a blank (the name search takes it, a code
 * ignores it); null for anything else.
 */
private fun padChar(codePoint: Int): String? {
    val ch = codePoint.toChar()
    return ch.toString().takeIf { codePoint in 0 until ASCII_END && (ch.isLetterOrDigit() || it == TIMES || it == NAME_BLANK) }
}

@Composable
private fun KeyRow(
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
private fun RowScope.PadKey(
    label: String,
    tag: String,
    color: Color = PiliTheme.colors.textPrimary,
    fill: Color? = null,
    weight: Float = 1f,
    height: androidx.compose.ui.unit.Dp? = null,
    small: Boolean = false,
    letter: Boolean = false,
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
                style = t.body.copy(fontSize = if (small) t.sizeLg else t.sizeXl, fontWeight = FontWeight.Bold),
                color = color,
                textAlign = TextAlign.Center,
            )
            sub?.let { Text(it, style = t.body.copy(fontSize = t.sizeXs, fontWeight = FontWeight.Bold), color = c.textSecondary) }
        }
    }
}
