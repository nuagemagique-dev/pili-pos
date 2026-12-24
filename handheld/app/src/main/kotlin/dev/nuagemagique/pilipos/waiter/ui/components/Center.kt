package dev.nuagemagique.pilipos.waiter.ui.components

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.waiter.ui.format.formatEuro
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme

private const val TURN_MS = 900
private const val FULL_TURN = 360f
private const val QUARTER = 90f
private const val TOP = -135f

/** One state in the middle of the screen: payment, ticket, refusal. Scrolls when a text is long. */
@Composable
fun CenterState(content: @Composable ColumnScope.() -> Unit) {
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        Column(
            Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(16.dp),
            content = content,
        )
    }
}

/** The title of a [CenterState]. */
@Composable
fun CenterTitle(
    text: String,
    size: TextUnit = 26.sp,
    color: Color = PiliTheme.colors.textPrimary,
) {
    val type = PiliTheme.typography
    Text(
        text,
        style = type.title.copy(fontSize = size, lineHeight = size * TITLE_LINE),
        color = color,
        textAlign = TextAlign.Center,
    )
}

private const val TITLE_LINE = 1.2f

/** A text of a [CenterState]; [quiet] is the grey one. */
@Composable
fun CenterText(
    text: String,
    modifier: Modifier = Modifier,
    quiet: Boolean = false,
) {
    Text(
        text,
        modifier = modifier,
        style = PiliTheme.typography.body.copy(fontSize = if (quiet) 16.sp else 18.sp, lineHeight = 24.sp),
        color = if (quiet) PiliTheme.colors.textSecondary else PiliTheme.colors.textPrimary,
        textAlign = TextAlign.Center,
    )
}

/** The amount to charge, or charged: 44 sp figures. */
@Composable
fun BigAmount(cents: Long) {
    val type = PiliTheme.typography
    Text(
        formatEuro(cents),
        style = type.price.copy(fontSize = 44.sp, lineHeight = 52.sp),
        color = PiliTheme.colors.textPrimary,
        maxLines = 1,
    )
}

/** An icon on a coloured disc of 88 dp. */
@Composable
fun IconDisc(
    icon: ImageVector,
    fill: Color,
) {
    Box(Modifier.size(88.dp).background(fill, CircleShape), contentAlignment = Alignment.Center) {
        Icon(icon, contentDescription = null, tint = PiliTheme.colors.textOnAccent, modifier = Modifier.size(48.dp))
    }
}

/** Something runs. */
@Composable
fun Spinner(
    size: Dp = 64.dp,
    stroke: Dp = 6.dp,
) {
    val turn by rememberInfiniteTransition(label = "spinner").animateFloat(
        initialValue = 0f,
        targetValue = FULL_TURN,
        animationSpec = infiniteRepeatable(tween(TURN_MS, easing = LinearEasing)),
        label = "turn",
    )
    val track = PiliTheme.colors.bgPressed
    val hand = PiliTheme.colors.textPrimary
    Canvas(Modifier.size(size)) {
        val width = stroke.toPx()
        val inset = Offset(width / 2, width / 2)
        val area = Size(this.size.width - width, this.size.height - width)
        drawArc(track, 0f, FULL_TURN, useCenter = false, topLeft = inset, size = area, style = Stroke(width))
        drawArc(hand, TOP + turn, QUARTER, useCenter = false, topLeft = inset, size = area, style = Stroke(width))
    }
}

/** A framed warning, amber or red. */
@Composable
fun WarnBox(
    color: Color,
    content: @Composable ColumnScope.() -> Unit,
) {
    Column(
        Modifier
            .fillMaxWidth()
            .border(2.dp, color, RoundedCornerShape(PiliTheme.dimens.radiusLg))
            .padding(horizontal = 16.dp, vertical = 20.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(12.dp),
        content = content,
    )
}
