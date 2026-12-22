package dev.nuagemagique.pilipos.feature.order

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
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
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEvent
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.key.utf16CodePoint
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.ui.components.tapScale
import dev.nuagemagique.pilipos.ui.format.formatCents
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme

/** Width of the pad, a narrow column between the product grid and the cart (`.code-pad` of `CodePad.vue`). */
internal val CodePadWidth = 360.dp

internal val CodeFieldHeight = 64.dp
private val MessageHeight = 44.dp
private val KeyHeight = 64.dp

/** Letters sit on the four columns of the key block, so digits and letters read as one keypad. */
private const val LETTERS_PER_ROW = 4

private val PadPadding = 12.dp
private val DigitRows = listOf(listOf("7", "8", "9"), listOf("4", "5", "6"), listOf("1", "2", "3"))

/** Share of the digit columns in the key block; the last quarter holds backspace, the quantity key and OK. */
private const val DIGITS_WEIGHT = 3f

/** What the pad can ask for. */
internal data class CodePadActions(
    val onKey: (String) -> Unit = {},
    val onBackspace: () -> Unit = {},
    val onClear: () -> Unit = {},
    val onSubmit: () -> Unit = {},
)

/**
 * The pad of the order entry by menu code (`CodePad.vue`), a narrow column beside the product grid, laid out like the
 * keypad XudoX staff know: the field (the code, the quantity as a pill, a clear button), the line telling what OK will
 * do, the digits with backspace, the quantity key and OK on their right, then the letters the menu codes use. Only the
 * letters scroll when the screen is short: the digits and OK never leave it. The grid shows the products whose code
 * starts with the typed text. A physical keyboard types into the pad while it has the focus (taken when it opens).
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
                .drawBehind { drawLine(c.border, Offset(0f, 0f), Offset(0f, size.height), strokeWidth = 1.dp.toPx()) }
                .focusRequester(focus)
                .focusable()
                .onKeyEvent { hardwareKey(it, actions) }
                .padding(PadPadding)
                .testTag("code_pad"),
        verticalArrangement = Arrangement.spacedBy(d.spaceSm),
    ) {
        CodeField(pad.text, tone, actions.onClear)
        CodeMessageLine(pad.message, tone)
        KeyBlock(actions)
        if (pad.noCodes) {
            Text(
                text = uiText(R.string.ui_order_code_none),
                style = PiliTheme.typography.body.copy(fontWeight = PiliTheme.typography.weightBold),
                color = c.accentWarning,
                modifier = Modifier.testTag("code_pad_no_codes"),
            )
        }
        Column(
            modifier = Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(d.spaceSm),
        ) {
            pad.letters.chunked(LETTERS_PER_ROW).forEach { row ->
                KeyRow(Modifier.fillMaxWidth()) {
                    row.forEach { l -> PadKey(l, "code_key_$l", height = KeyHeight, small = true) { actions.onKey(l) } }
                    repeat(LETTERS_PER_ROW - row.size) { Box(Modifier.weight(1f)) }
                }
            }
        }
    }
}

/** The digits on the left; backspace, the quantity key and a double-height OK on the right. */
@Composable
private fun KeyBlock(actions: CodePadActions) {
    val c = PiliTheme.colors
    val gap = PiliTheme.dimens.spaceSm
    Row(
        modifier = Modifier.fillMaxWidth().height(KeyHeight * 4 + gap * 3),
        horizontalArrangement = Arrangement.spacedBy(gap),
    ) {
        Column(Modifier.weight(DIGITS_WEIGHT).fillMaxHeight(), verticalArrangement = Arrangement.spacedBy(gap)) {
            DigitRows.forEach { row -> KeyRow(Modifier.weight(1f)) { row.forEach { k -> CharKey(k, actions) } } }
            KeyRow(Modifier.weight(1f)) { CharKey("0", actions) }
        }
        Column(Modifier.weight(1f).fillMaxHeight(), verticalArrangement = Arrangement.spacedBy(gap)) {
            KeyRow(Modifier.height(KeyHeight)) {
                PadKey("⌫", "code_key_back", c.textSecondary, description = vueText("code_pad_backspace")) { actions.onBackspace() }
            }
            KeyRow(Modifier.height(KeyHeight)) {
                PadKey("×", "code_key_times", sub = vueText("code_pad_quantity")) { actions.onKey(TIMES) }
            }
            KeyRow(Modifier.weight(1f)) {
                PadKey("OK", "code_key_ok", c.textOnAccent, fill = c.accentSuccess) { actions.onSubmit() }
            }
        }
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

/** The pad key a typed character stands for: an ASCII letter or digit, or `*`; null for anything else. */
private fun padChar(codePoint: Int): String? {
    val ch = codePoint.toChar()
    return ch.toString().takeIf { codePoint in 0 until ASCII_END && (ch.isLetterOrDigit() || it == TIMES) }
}

/** The text of the line under the field. */
@Composable
internal fun codeMessageText(message: CodeMessage): String {
    fun line(
        quantity: Int,
        item: uniffi.pos_ffi.MenuItem,
    ) = "$quantity × ${item.name} · ${formatCents(item.priceCents * quantity)}"
    return refusalText(message)
        ?: when (message) {
            is CodeMessage.WaitingProduct -> vueText("code_pad_multiplier", "n" to message.quantity)
            is CodeMessage.Results -> vueText("code_pad_results", "n" to message.count)
            is CodeMessage.Match -> line(message.quantity, message.item)
            is CodeMessage.Added -> "✓ " + line(message.quantity, message.item)
            is CodeMessage.Counted -> "${message.item.name} × ${message.quantity}"
            else -> vueText("code_pad_hint")
        }
}

/** The text of a refusal of the pad; null for any other message. */
@Composable
private fun refusalText(message: CodeMessage): String? =
    when (message) {
        CodeMessage.Invalid -> vueText("code_pad_invalid")
        is CodeMessage.Unknown -> vueText("code_pad_unknown", "code" to message.code)
        is CodeMessage.Ambiguous -> vueText("code_pad_ambiguous", "code" to message.code)
        CodeMessage.NoMultiplier -> vueText("code_pad_no_multiplier")
        CodeMessage.SoldOut -> vueText("err_product_sold_out")
        CodeMessage.NoResult -> vueText("code_pad_no_result")
        else -> null
    }

@Composable
private fun CodeMessageLine(
    message: CodeMessage,
    tone: CodeTone,
) {
    val c = PiliTheme.colors
    val t = PiliTheme.typography
    val color =
        when (tone) {
            CodeTone.Hint -> c.textSecondary
            CodeTone.Match -> c.textPrimary
            CodeTone.Error -> c.accentDanger
            CodeTone.Done -> c.accentSuccess
        }
    Text(
        text = codeMessageText(message),
        style = t.body.copy(fontSize = t.sizeMd, fontWeight = if (tone == CodeTone.Hint) t.weightNormal else t.weightBold),
        color = color,
        modifier =
            Modifier
                .fillMaxWidth()
                .heightIn(min = MessageHeight)
                .semantics { liveRegion = LiveRegionMode.Polite }
                .testTag("code_pad_message"),
    )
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
    description: String? = null,
    sub: String? = null,
    onClick: () -> Unit,
) {
    val c = PiliTheme.colors
    val t = PiliTheme.typography
    val source = remember { MutableInteractionSource() }
    val pressed by source.collectIsPressedAsState()
    Box(
        modifier =
            Modifier
                .weight(weight)
                .then(if (height != null) Modifier.height(height) else Modifier.fillMaxHeight())
                .tapScale(source)
                .background(fill ?: if (pressed) c.bgPressed else c.bgSurface, RoundedCornerShape(PiliTheme.dimens.radiusMd))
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
