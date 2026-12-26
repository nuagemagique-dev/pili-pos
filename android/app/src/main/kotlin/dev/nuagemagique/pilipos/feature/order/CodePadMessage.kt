package dev.nuagemagique.pilipos.feature.order

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.ui.format.formatCents
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme

private val MessageHeight = 44.dp
private val MessageLine = 22.sp

/** Three lines of the message: room kept while the letters carry names, so that a key never moves under the finger. */
internal val MessageRoom = 66.dp

// The line under the field of the code pad (`.message` of `CodePad.vue`).

/** The text of the line under the field; nothing on the empty field, the keys carry their categories. */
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
            CodeMessage.NameHint -> uiText(R.string.ui_order_name_hint)
            is CodeMessage.Counted -> "${message.item.name} × ${message.quantity}"
            else -> ""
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
        CodeMessage.NoName -> uiText(R.string.ui_order_name_none)
        else -> null
    }

@Composable
internal fun CodeMessageLine(
    message: CodeMessage,
    tone: CodeTone,
    modifier: Modifier = Modifier,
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
        style =
            t.body.copy(
                fontSize = t.sizeMd,
                lineHeight = MessageLine,
                fontWeight = if (tone == CodeTone.Hint) t.weightNormal else t.weightBold,
            ),
        color = color,
        modifier =
            modifier
                .fillMaxWidth()
                .heightIn(min = MessageHeight)
                .semantics { liveRegion = LiveRegionMode.Polite }
                .testTag("code_pad_message"),
    )
}
