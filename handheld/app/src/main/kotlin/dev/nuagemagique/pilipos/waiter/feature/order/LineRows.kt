package dev.nuagemagique.pilipos.waiter.feature.order

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.StickyNote2
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.Remove
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.core.DraftLine
import dev.nuagemagique.pilipos.waiter.core.OrderLineView
import dev.nuagemagique.pilipos.waiter.data.MenuEntry
import dev.nuagemagique.pilipos.waiter.feature.tables.Tag
import dev.nuagemagique.pilipos.waiter.feature.tables.TagTone
import dev.nuagemagique.pilipos.waiter.i18n.LocalLanguage
import dev.nuagemagique.pilipos.waiter.i18n.shown
import dev.nuagemagique.pilipos.waiter.i18n.txt
import dev.nuagemagique.pilipos.waiter.ui.components.Hairline
import dev.nuagemagique.pilipos.waiter.ui.components.IconSquare
import dev.nuagemagique.pilipos.waiter.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.waiter.ui.components.SmallButton
import dev.nuagemagique.pilipos.waiter.ui.components.lineCategory
import dev.nuagemagique.pilipos.waiter.ui.components.productDetail
import dev.nuagemagique.pilipos.waiter.ui.format.formatEuro
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme

private const val LOCKED_ALPHA = 0.6f

/** A line on the till: ✓ once the FDM signed it. The menu gives the code, the category and the Chinese name. */
@Composable
internal fun SentLineRow(
    line: OrderLineView,
    entry: MenuEntry?,
    signed: Boolean,
) {
    val type = PiliTheme.typography
    val names = entry?.product?.names
    LineLayout(
        mark = if (signed) "✓" else "",
        quantity = line.quantity,
        name = names?.shown() ?: line.name,
        detail =
            productDetail(
                entry?.product?.code,
                names?.let { lineCategory(it, entry.category.names, LocalLanguage.current) },
                line.options,
                line.note,
                type.familyFigures,
                PiliTheme.colors.accentWarning,
            ),
        cents = line.totalCents,
    )
    Hairline()
}

/** A line to send. Open, it has its four actions; faded and closed while a send runs. */
@Composable
internal fun DraftLineRow(
    line: DraftLine,
    open: Boolean,
    editable: Boolean,
    onToggle: () -> Unit,
    actions: OrderActions,
) {
    val colors = PiliTheme.colors
    val type = PiliTheme.typography
    Column(
        Modifier
            .alpha(if (editable) 1f else LOCKED_ALPHA)
            .background(if (open) colors.bgSurface else colors.bgPrimary)
            .testTag("draft_${line.key}"),
    ) {
        Row(Modifier.height(IntrinsicSize.Min)) {
            Box(Modifier.width(5.dp).fillMaxHeight().background(colors.accentWarning))
            Box(Modifier.weight(1f).then(if (editable) Modifier.clickable(role = Role.Button, onClick = onToggle) else Modifier)) {
                LineLayout(
                    mark = "",
                    quantity = line.quantity,
                    name = line.names.shown(),
                    detail =
                        productDetail(
                            line.code,
                            lineCategory(line.names, line.category, LocalLanguage.current),
                            line.options.map { it.shown() },
                            line.note,
                            type.familyFigures,
                            colors.accentWarning,
                        ),
                    cents = line.totalCents,
                    soldOut = line.soldOut,
                    startPadding = 7,
                )
            }
        }
        if (open) LineActions(line, actions)
        Hairline()
    }
}

@Composable
private fun LineActions(
    line: DraftLine,
    actions: OrderActions,
) {
    val fill = PiliTheme.colors.bgPrimary
    Row(
        Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, bottom = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        IconSquare(
            Icons.Outlined.Remove,
            txt(R.string.hh_line_less),
            { actions.onQuantity(line.key, line.quantity - 1) },
            Modifier.testTag("line_less"),
            fill,
        )
        IconSquare(
            Icons.Outlined.Add,
            txt(R.string.hh_line_more),
            { actions.onQuantity(line.key, line.quantity + 1) },
            Modifier.testTag("line_more"),
            fill,
        )
        SmallButton(
            txt(R.string.hh_note_button),
            { actions.onNote(line.key) },
            Modifier.background(fill, RoundedCornerShape(PiliTheme.dimens.radiusMd)).testTag("line_note"),
            PiliButtonVariant.Ghost,
            Icons.AutoMirrored.Outlined.StickyNote2,
        )
        SmallButton(
            txt(R.string.hh_order_delete),
            { actions.onQuantity(line.key, 0) },
            Modifier.weight(1f).testTag("line_delete"),
            PiliButtonVariant.DangerOutline,
        )
    }
}

/** Mark, quantity, name over its detail, amount: one line of 56 dp or more. */
@Composable
private fun LineLayout(
    mark: String,
    quantity: Int,
    name: String,
    detail: AnnotatedString,
    cents: Long,
    soldOut: Boolean = false,
    startPadding: Int = 12,
) {
    val colors = PiliTheme.colors
    val type = PiliTheme.typography
    Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(start = startPadding.dp, end = 16.dp, top = 6.dp, bottom = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(mark, Modifier.width(16.dp), style = type.body.copy(fontSize = 16.sp), color = colors.textSecondary)
        Text(
            "$quantity×",
            modifier = Modifier.width(36.dp),
            style = type.price.copy(fontSize = 20.sp),
            color = colors.textPrimary,
            maxLines = 1,
            softWrap = false,
        )
        Column(Modifier.weight(1f)) {
            Text(
                name,
                style = type.body.copy(fontSize = 17.sp, lineHeight = 21.sp, fontWeight = type.weightBold),
                color = colors.textPrimary,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            if (detail.isNotEmpty()) {
                Text(detail, style = type.body.copy(fontSize = 14.sp, lineHeight = 18.sp), color = colors.textSecondary)
            }
            if (soldOut) Tag(txt(R.string.hh_menu_sold_out), TagTone.WARNING)
        }
        Text(formatEuro(cents), style = type.price.copy(fontSize = 17.sp), color = colors.textPrimary, maxLines = 1)
    }
}
