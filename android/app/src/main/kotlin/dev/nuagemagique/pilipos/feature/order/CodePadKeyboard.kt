package dev.nuagemagique.pilipos.feature.order

import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEvent
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.key.utf16CodePoint

/** A key of a physical keyboard: Enter, Backspace, Escape, a digit, a letter or `*`; true when the pad took it. */
internal fun hardwareKey(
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
