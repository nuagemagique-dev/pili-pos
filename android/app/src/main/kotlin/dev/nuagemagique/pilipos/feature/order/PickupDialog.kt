package dev.nuagemagique.pilipos.feature.order

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.ui.components.NumPad
import dev.nuagemagique.pilipos.ui.components.NumPadKey
import dev.nuagemagique.pilipos.ui.components.PiliButton
import dev.nuagemagique.pilipos.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.ui.components.PiliDialog
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme

private val DialogMaxWidth = 400.dp

/** The pickup time typed on the numeric pad (`timeKey`, `timeDisplay` and `timeValue` of `utils/takeaway.ts`). */
internal object PickupTime {
    private const val DIGITS = 4
    private const val HOUR_DIGITS = 2
    private val HourOfDay = Regex("(?:[01]\\d|2[0-3])[0-5]\\d")

    /** The digits after [key]: at most `HHMM`. */
    fun press(
        digits: String,
        key: NumPadKey,
    ): String =
        when (key) {
            NumPadKey.Backspace -> digits.dropLast(1)
            NumPadKey.Clear -> ""
            is NumPadKey.Digit -> if (digits.length >= DIGITS) digits else digits + key.digit
        }

    /** What is typed so far, "19:3_". */
    fun display(digits: String): String {
        val padded = digits.padEnd(DIGITS, '_')
        return padded.take(HOUR_DIGITS) + ":" + padded.drop(HOUR_DIGITS)
    }

    /** The time as the till stores it (`HH:MM`); null when it is not an hour of the day. */
    fun value(digits: String): String? = if (HourOfDay.matches(digits)) display(digits) else null
}

/**
 * "À emporter, payer au retrait" (`PickupDialog.vue`): when the customer comes, typed on the shared pad ("1930" reads
 * 19:30). Optional: "Sans heure" sends the order without one ([onConfirm] with null). Test tags: `pickup_dialog`,
 * `pickup_time`, `pickup_no_time`, `pickup_confirm`, plus the pad keys.
 */
@Composable
internal fun PickupDialog(
    initial: String?,
    onConfirm: (time: String?) -> Unit,
    onCancel: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var digits by rememberSaveable { mutableStateOf(initial.orEmpty().filter { it.isDigit() }) }
    val time = PickupTime.value(digits)
    val c = PiliTheme.colors
    val t = PiliTheme.typography
    Box(modifier = modifier.fillMaxSize().testTag("pickup_dialog")) {
        PiliDialog(
            title = vueText("pickup_title"),
            onDismissRequest = onCancel,
            maxWidth = DialogMaxWidth,
            actions = {
                PiliButton(
                    text = vueText("pickup_no_time"),
                    onClick = { onConfirm(null) },
                    variant = PiliButtonVariant.Secondary,
                    modifier = Modifier.testTag("pickup_no_time"),
                )
                PiliButton(
                    text = vueText("validate"),
                    onClick = { onConfirm(time) },
                    enabled = time != null,
                    modifier = Modifier.testTag("pickup_confirm"),
                )
            },
        ) {
            Column(
                modifier = Modifier.fillMaxWidth(),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceMd),
            ) {
                Text(text = vueText("pickup_time_hint"), style = t.body, color = c.textSecondary)
                Text(
                    text = PickupTime.display(digits),
                    style = t.figure.copy(fontSize = t.sizeXl),
                    color = c.accentPrimary,
                    modifier = Modifier.testTag("pickup_time"),
                )
                NumPad(
                    onKey = { key -> digits = PickupTime.press(digits, key) },
                    clearLabel = uiText(R.string.ui_common_numpad_clear),
                    backspaceLabel = uiText(R.string.ui_common_numpad_backspace),
                )
            }
        }
    }
}
