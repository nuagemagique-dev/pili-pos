package dev.nuagemagique.pilipos.waiter.feature.tables

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.core.TableBusy
import dev.nuagemagique.pilipos.waiter.core.TableCard
import dev.nuagemagique.pilipos.waiter.i18n.UiText
import dev.nuagemagique.pilipos.waiter.i18n.txt
import dev.nuagemagique.pilipos.waiter.ui.components.Avatar
import dev.nuagemagique.pilipos.waiter.ui.components.FitText
import dev.nuagemagique.pilipos.waiter.ui.components.tapScale
import dev.nuagemagique.pilipos.waiter.ui.format.formatEuro
import dev.nuagemagique.pilipos.waiter.ui.format.minutesSince
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme

internal val TileHeight = 96.dp

@Suppress("MagicNumber")
private val OccupiedBorder = Color(0xFF3B4147)

/** The weight of the last line of a tile. */
internal enum class TagTone { PLAIN, WARNING, DANGER, QUIET }

/** The last line of a tile, the first that applies (UX section 4). */
internal fun lastLineOf(
    card: TableCard,
    minutes: Long?,
): Pair<UiText?, TagTone> =
    when {
        card.busy == TableBusy.PAYMENT_UNKNOWN -> UiText(R.string.hh_tables_payment_unknown) to TagTone.DANGER
        card.busy == TableBusy.PAYMENT_IN_PROGRESS -> UiText(R.string.hh_tables_paying) to TagTone.QUIET
        card.draftCount > 0u -> UiText(R.string.hh_tables_draft) to TagTone.WARNING
        card.busy == TableBusy.ON_TILL -> UiText(R.string.hh_tables_on_till) to TagTone.QUIET
        card.preBillPrinted -> UiText(R.string.hh_tables_pre_bill) to TagTone.WARNING
        card.orderId == null -> UiText(R.string.hh_tables_free) to TagTone.PLAIN
        else -> minutes?.let { UiText(R.string.hh_minutes, it.toString()) } to TagTone.PLAIN
    }

/** One table: outline only when it is free, filled with an order or a draft. */
@Composable
internal fun TableTile(
    card: TableCard,
    onClick: () -> Unit,
) {
    val colors = PiliTheme.colors
    val type = PiliTheme.typography
    val occupied = card.orderId != null || card.draftCount > 0u
    val shape = RoundedCornerShape(PiliTheme.dimens.radiusMd)
    val source = remember { MutableInteractionSource() }
    Column(
        Modifier
            .fillMaxWidth()
            .height(TileHeight)
            .tapScale(source)
            .then(if (occupied) Modifier.background(colors.bgSurface, shape) else Modifier)
            .border(1.dp, if (occupied) OccupiedBorder else colors.border, shape)
            .clickable(source, indication = null, role = Role.Button, onClick = onClick)
            .testTag("table_${card.number}")
            .padding(8.dp),
        verticalArrangement = Arrangement.SpaceBetween,
    ) {
        Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween, Alignment.CenterVertically) {
            Text(
                card.label,
                style = type.price.copy(fontSize = 22.sp, lineHeight = 26.sp),
                color = if (occupied) colors.textPrimary else colors.textSecondary,
                maxLines = 1,
                softWrap = false,
                modifier = Modifier.weight(1f, fill = false),
            )
            card.openedByInitial?.let { Avatar(it, 24.dp, fill = colors.bgSecondary) }
        }
        if (card.orderId != null) {
            Text(
                formatEuro(card.totalCents),
                style = type.price.copy(fontSize = 16.sp, lineHeight = 18.sp),
                color = colors.textPrimary,
                maxLines = 1,
                softWrap = false,
            )
        }
        val (text, tone) = lastLineOf(card, card.openedAt?.let { minutesSince(it) })
        if (text != null) Tag(txt(text), tone)
    }
}

/** A short state; on a fill when it needs attention. */
@Composable
internal fun Tag(
    text: String,
    tone: TagTone,
) {
    val colors = PiliTheme.colors
    val type = PiliTheme.typography
    val fill =
        when (tone) {
            TagTone.PLAIN -> Color.Transparent
            TagTone.WARNING -> colors.accentWarning
            TagTone.DANGER -> colors.accentDanger
            TagTone.QUIET -> colors.bgPressed
        }
    val plain = tone == TagTone.PLAIN
    Box(
        Modifier
            .height(20.dp)
            .background(fill, RoundedCornerShape(6.dp))
            .padding(horizontal = if (plain) 0.dp else 6.dp),
        contentAlignment = Alignment.CenterStart,
    ) {
        FitText(
            text,
            style = type.body.copy(fontSize = 14.sp, lineHeight = 20.sp, fontWeight = if (plain) type.weightNormal else type.weightBold),
            color =
                when (tone) {
                    TagTone.PLAIN -> colors.textSecondary
                    TagTone.QUIET -> colors.textPrimary
                    else -> colors.textOnAccent
                },
            minSize = 12.sp,
        )
    }
}
