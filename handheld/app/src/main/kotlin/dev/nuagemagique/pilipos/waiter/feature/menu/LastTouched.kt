package dev.nuagemagique.pilipos.waiter.feature.menu

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.StickyNote2
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.Remove
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.core.DraftLine
import dev.nuagemagique.pilipos.waiter.data.TableState
import dev.nuagemagique.pilipos.waiter.i18n.LocalLanguage
import dev.nuagemagique.pilipos.waiter.i18n.shown
import dev.nuagemagique.pilipos.waiter.i18n.txt
import dev.nuagemagique.pilipos.waiter.ui.components.Hairline
import dev.nuagemagique.pilipos.waiter.ui.components.IconSquare
import dev.nuagemagique.pilipos.waiter.ui.components.lineCategory
import dev.nuagemagique.pilipos.waiter.ui.components.productDetail
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme

/** The strip of the line touched last, with minus, plus and note. Nothing before something was added. */
@Composable
internal fun LastTouched(
    order: TableState,
    actions: MenuActions,
) {
    val line = order.draft?.lines?.firstOrNull { it.key == order.touchedKey } ?: return
    val editable = order.isEditable()
    val fill = PiliTheme.colors.bgPressed
    Column(Modifier.testTag("last_touched")) {
        Hairline()
        Row(
            Modifier
                .fillMaxWidth()
                .height(64.dp)
                .background(flash(order.touches, PiliTheme.colors.bgSurface))
                .padding(start = 16.dp, end = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            LineTitle(line, Modifier.weight(1f))
            IconSquare(
                Icons.Outlined.Remove,
                txt(R.string.hh_line_less),
                { actions.onQuantity(line.key, line.quantity - 1) },
                Modifier.testTag("less"),
                fill,
                editable,
            )
            IconSquare(
                Icons.Outlined.Add,
                txt(R.string.hh_line_more),
                { actions.onQuantity(line.key, line.quantity + 1) },
                Modifier.testTag("more"),
                fill,
                editable,
            )
            IconSquare(
                Icons.AutoMirrored.Outlined.StickyNote2,
                txt(R.string.hh_note_title),
                { actions.onNote(line.key) },
                Modifier.testTag("note"),
                fill,
                editable,
            )
        }
    }
}

@Composable
private fun LineTitle(
    line: DraftLine,
    modifier: Modifier,
) {
    val type = PiliTheme.typography
    val colors = PiliTheme.colors
    Column(modifier) {
        Text(
            buildAnnotatedString {
                withStyle(SpanStyle(fontFamily = type.familyFigures)) { append("${line.quantity}× ") }
                append(line.names.shown())
            },
            style = type.body.copy(fontSize = 16.sp, lineHeight = 20.sp, fontWeight = type.weightBold),
            color = colors.textPrimary,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Text(
            productDetail(
                line.code,
                lineCategory(line.names, line.category, LocalLanguage.current),
                line.options.map { it.shown() },
                line.note,
                type.familyFigures,
                colors.accentWarning,
            ),
            style = type.body.copy(fontSize = 14.sp, lineHeight = 18.sp),
            color = colors.textSecondary,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** [rest], and green for a moment each time [touches] grows. */
@Composable
internal fun flash(
    touches: Int,
    rest: Color,
): Color {
    var seen by remember { mutableStateOf(touches) }
    val lit = seen != touches
    LaunchedEffect(touches) { seen = touches }
    val color by animateColorAsState(
        targetValue = if (lit) PiliTheme.colors.accentSuccess else rest,
        animationSpec = if (lit) snap() else tween(PiliTheme.dimens.flashDurationMs),
        label = "flash",
    )
    return color
}
