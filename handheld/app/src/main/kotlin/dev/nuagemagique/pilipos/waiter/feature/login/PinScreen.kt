package dev.nuagemagique.pilipos.waiter.feature.login

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.keyframes
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.i18n.errorText
import dev.nuagemagique.pilipos.waiter.i18n.txt
import dev.nuagemagique.pilipos.waiter.ui.components.BackPress
import dev.nuagemagique.pilipos.waiter.ui.components.Lead
import dev.nuagemagique.pilipos.waiter.ui.components.NumPad
import dev.nuagemagique.pilipos.waiter.ui.components.NumPadKey
import dev.nuagemagique.pilipos.waiter.ui.components.Screen
import dev.nuagemagique.pilipos.waiter.ui.components.Shell
import dev.nuagemagique.pilipos.waiter.ui.components.WaiterHeader
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme

private const val SHAKE_MS = 300
private const val SHAKE_DP = 10f
private const val SHAKE_SWINGS = 6

/** The PIN of one person (L2, L3): the 4th digit logs in. */
@Composable
fun PinScreen(
    shell: Shell,
    pin: PinState,
    onKey: (NumPadKey) -> Unit,
    onBack: () -> Unit,
) {
    BackPress(onBack = onBack)
    Screen(
        shell = shell,
        header = {
            WaiterHeader(
                pin.member.name,
                subtitle = txt(roleText(pin.member.role)),
                lead = Lead.BACK,
                onBack = onBack,
                light = shell.light,
            )
        },
    ) {
        Column(
            Modifier.weight(1f).fillMaxWidth().padding(bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(24.dp, Alignment.Bottom),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text(txt(R.string.hh_pin_title), style = PiliTheme.typography.body, color = PiliTheme.colors.textSecondary)
            Dots(pin.digits, pin.refusals)
            PinLine(pin)
            NumPad(
                onKey = onKey,
                clearLabel = txt(R.string.hh_pin_clear),
                backspaceLabel = txt(R.string.hh_pin_backspace),
                enabled = pin.enabled,
            )
        }
    }
}

@Composable
private fun PinLine(pin: PinState) {
    val type = PiliTheme.typography
    val error = pin.error
    val text =
        when {
            error != null -> txt(errorText(error))
            pin.checking -> txt(R.string.hh_pin_checking)
            else -> txt(R.string.hh_pin_hint)
        }
    Box(Modifier.heightIn(min = 48.dp).padding(horizontal = 24.dp)) {
        Text(
            text,
            modifier = Modifier.testTag("pin_line"),
            style =
                type.body.copy(
                    fontSize = 17.sp,
                    lineHeight = 23.sp,
                    fontWeight =
                        if (error !=
                            null
                        ) {
                            type.weightBold
                        } else {
                            type.weightNormal
                        },
                ),
            color = if (error != null) PiliTheme.colors.accentDanger else PiliTheme.colors.textSecondary,
            textAlign = TextAlign.Center,
        )
    }
}

/** One dot per digit; they shake when the PIN is wrong. */
@Composable
private fun Dots(
    filled: Int,
    refusals: Int,
) {
    val colors = PiliTheme.colors
    val shift = remember { Animatable(0f) }
    LaunchedEffect(refusals) {
        if (refusals == 0) return@LaunchedEffect
        shift.animateTo(
            0f,
            keyframes {
                durationMillis = SHAKE_MS
                repeat(SHAKE_SWINGS) { swing -> (if (swing % 2 == 0) SHAKE_DP else -SHAKE_DP) at SHAKE_MS * swing / SHAKE_SWINGS }
            },
        )
    }
    Row(
        Modifier.graphicsLayer { translationX = shift.value * density },
        horizontalArrangement = Arrangement.spacedBy(20.dp),
    ) {
        repeat(PIN_LENGTH) { index ->
            val on = index < filled
            Box(
                Modifier
                    .size(20.dp)
                    .then(if (on) Modifier.background(colors.textPrimary, CircleShape) else Modifier)
                    .border(2.dp, if (on) colors.textPrimary else colors.textSecondary, CircleShape)
                    .semantics { selected = on }
                    .testTag("pin_dot_$index"),
            )
        }
    }
}
