package dev.nuagemagique.pilipos.ui.scaffold

import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.ui.components.tapScale
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme

/** What the order badge keeps before the operator's name shrinks: a number and the start of a name. */
private val BadgeRoom = 220.dp

/** What the operator's name keeps in the fullest header. */
private val UserRoom = 140.dp

private val EditMarkSize = 20.dp

/**
 * The left half of the header, in the room the navigation leaves it: the navigation and the lock never shrink, this does.
 * [fixed] (logo and lights) keeps its width. When the rest does not fit, the clock goes first, then the operator's name
 * and the order [badge] are cut with an ellipsis.
 */
@Composable
internal fun HeaderStart(
    gap: Dp,
    fixed: @Composable () -> Unit,
    user: @Composable () -> Unit,
    badge: @Composable () -> Unit,
    clock: @Composable () -> Unit,
    modifier: Modifier = Modifier,
) {
    Layout(contents = listOf(fixed, user, badge, clock), modifier = modifier) { parts, constraints ->
        val (fixedPart, userPart, badgePart) = parts
        val clockPart = parts.last()
        val space = gap.roundToPx()
        val height = constraints.maxHeight
        val loose = Constraints(maxHeight = height)

        val lead = fixedPart.map { it.measure(loose) }
        val room = constraints.maxWidth - lead.sumOf { it.width + space }
        val badgeWish = badgePart.sumOf { minOf(it.maxIntrinsicWidth(height), BadgeRoom.roundToPx()) + space }
        val userWish = userPart.sumOf { it.maxIntrinsicWidth(height) }
        val clockWish = clockPart.sumOf { it.maxIntrinsicWidth(height) + space }

        val time = if (userWish + badgeWish + clockWish <= room) clockPart.map { it.measure(loose) } else emptyList()
        val rest = room - time.sumOf { it.width + space }
        val userMax = (rest - badgeWish).coerceAtLeast(UserRoom.roundToPx())
        val names = userPart.map { it.measure(loose.copy(maxWidth = userMax)) }
        val badgeMax = (rest - names.sumOf { it.width + space }).coerceAtLeast(0)
        val badges = badgePart.map { it.measure(loose.copy(maxWidth = badgeMax)) }

        layout(constraints.maxWidth, height) {
            var x = 0
            (lead + names + badges + time).forEach {
                it.placeRelative(x, Alignment.CenterVertically.align(it.height, height))
                x += it.width + space
            }
        }
    }
}

/**
 * The amber badge of a takeaway: "E-61 · Dupont" (the lit "À emporter" button says the rest), or "À emporter" before it has a
 * number. The number is always whole, the name ends in an ellipsis when the header is full. While the customer can be
 * edited the badge is the button that does it, 56 dp high. Test tag: `header_takeaway_badge`.
 */
@Composable
internal fun TakeawayBadge(
    state: HeaderUiState,
    onEditCustomer: () -> Unit,
) {
    val c = PiliTheme.colors
    val d = PiliTheme.dimens
    val t = PiliTheme.typography
    val style = t.body.copy(fontSize = t.sizeLg, fontWeight = t.weightHeavy)
    val source = remember { MutableInteractionSource() }
    val action = vueText(if (state.hasCustomer) "takeaway_edit_customer" else "takeaway_add_name").takeIf { state.customerEditable }
    val title = TakeawayText.title(vueText("takeaway_badge"), state.takeawayLabel, state.customerName)
    val label = listOfNotNull(title, action).joinToString(" · ")
    val name = state.customerName?.trim()?.ifEmpty { null } ?: action
    val button =
        Modifier.tapScale(source).clickable(
            interactionSource = source,
            indication = null,
            role = Role.Button,
            onClick = onEditCustomer,
        )
    Row(
        modifier =
            Modifier
                .height(if (action != null) 56.dp else 48.dp)
                .then(if (action != null) button else Modifier)
                .semantics(mergeDescendants = true) { contentDescription = label }
                .testTag("header_takeaway_badge")
                .border(1.dp, c.accentWarning, RoundedCornerShape(d.radiusSm))
                .padding(horizontal = 14.dp),
        horizontalArrangement = Arrangement.spacedBy(d.spaceSm),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(state.takeawayLabel ?: vueText("takeaway_badge"), style = style, color = c.accentWarning, maxLines = 1, softWrap = false)
        if (state.takeawayLabel != null && name != null) {
            Text(
                text = "· $name",
                style = style,
                color = c.accentWarning,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
        }
        if (action != null) {
            Box(Modifier.size(EditMarkSize)) { Icon(Icons.Filled.Edit, contentDescription = null, tint = c.accentWarning) }
        }
    }
}
