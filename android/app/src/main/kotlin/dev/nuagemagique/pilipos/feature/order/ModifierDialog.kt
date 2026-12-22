package dev.nuagemagique.pilipos.feature.order

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.ui.components.PiliButton
import dev.nuagemagique.pilipos.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.ui.components.PiliDialog
import dev.nuagemagique.pilipos.ui.components.tapScale
import dev.nuagemagique.pilipos.ui.format.formatCents
import dev.nuagemagique.pilipos.ui.format.formatEuro
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.CartLine
import uniffi.pos_ffi.MenuItem
import uniffi.pos_ffi.ModifierGroup
import uniffi.pos_ffi.Modifier as ProductOption

/** Options per row of a group (`repeat(auto-fill, minmax(180px, 1fr))` at the width of the dialog). */
private const val OPTIONS_PER_ROW = 3

/** Share of the accent colour mixed into the background of a picked option. */
private const val PICKED_ALPHA = 0.18f

private val DialogMaxWidth = 720.dp
private val GroupsMaxHeight = 560.dp
private val OptionMinHeight = 64.dp
private val LessWidth = 56.dp

/**
 * The options picked in a [ModifierDialog] (UX study 2026-12-22; Android only so far): how many times each one. A group whose maximum
 * is 1 is a single choice: a new pick replaces the previous one. In the other groups a tap adds one more of the option
 * (two miso soups in a set menu), up to the group maximum, and [removeOne] takes one back. With [forWeight] (a bowl,
 * whose options are lines of their own) an option is picked once and toggles. Pure, so the rules are tested without a
 * screen. No amount is involved (PD208, PD219).
 */
internal data class ModifierPicks(
    val counts: Map<Long, Int> = emptyMap(),
    val forWeight: Boolean = false,
) {
    /** The ids the engine gets: an option picked twice is there twice. */
    val ids: List<Long> get() = counts.flatMap { (id, count) -> List(count) { id } }

    /** How many times [optionId] is picked. */
    fun of(optionId: Long): Int = counts[optionId] ?: 0

    /** How many picks [group] has. */
    fun countIn(group: ModifierGroup): Int = group.options.sumOf { of(it.id) }

    /** Whether an option of [group] can be picked more than once. */
    fun repeats(group: ModifierGroup): Boolean = !forWeight && group.max != 1L

    /** The picks after a tap on [optionId] of [group]. */
    fun tap(
        group: ModifierGroup,
        optionId: Long,
    ): ModifierPicks {
        val max = group.max
        val count = of(optionId)
        return when {
            count > 0 && !repeats(group) -> copy(counts = counts - optionId)
            max == 1L -> copy(counts = counts - group.options.map { it.id }.toSet() + (optionId to 1))
            max != null && countIn(group) >= max -> this
            else -> copy(counts = counts + (optionId to count + 1))
        }
    }

    /** One [optionId] less. */
    fun removeOne(optionId: Long): ModifierPicks =
        copy(counts = if (of(optionId) > 1) counts + (optionId to of(optionId) - 1) else counts - optionId)

    /** True when every group has between its minimum and its maximum picks. */
    fun isValid(groups: List<ModifierGroup>): Boolean =
        groups.all { group ->
            val picked = countIn(group).toLong()
            val max = group.max
            picked >= group.min && (max == null || picked <= max)
        }

    companion object {
        /** Nothing picked, or the options [line] has as far as [groups] still offer them. */
        fun of(
            line: CartLine?,
            groups: List<ModifierGroup>,
            forWeight: Boolean,
        ): ModifierPicks {
            val offered = groups.flatMap { it.options }.map { it.id }.toSet()
            val counts = lineOptionIds(line?.modifiersJson).filter { it in offered }.groupingBy { it }.eachCount()
            return ModifierPicks(counts, forWeight)
        }
    }
}

/** The rule line of a group (`rule()` of `ModifierDialog.vue`). */
@Composable
private fun ruleText(group: ModifierGroup): String {
    val min = group.min
    val max = group.max
    if (max == null) return if (min > 0) vueText("modifier_required", "min" to min) else vueText("modifier_optional")
    return when {
        min > 0 && max == min -> vueText("modifier_required", "min" to min)
        min > 0 -> vueText("modifier_range", "min" to min, "max" to max)
        else -> vueText("modifier_up_to", "max" to max)
    }
}

/**
 * The option picker of a product (`ModifierDialog.vue`): the groups of the mirrored catalog, a group with a maximum
 * of one being a single choice. The product price and the price of each option are shown as they are; no total is
 * computed (PD208, PD219), the engine prices the line. Confirm is enabled when every group is within its limits and
 * calls [onConfirm] with the picked option ids (an option picked twice is there twice). With [forWeight] (a product
 * sold by weight, a malatang bowl and its broth) the price shown is per kilo and confirm reads "Peser": the bowl is
 * weighed with the picks. With [changes] (a cart line, "Modifier") it opens on the options of the line and confirm
 * reads "Modifier": they change for the whole line.
 *
 * Test tags: `modifier_dialog` (root), `modifier_group_<id>`, `modifier_option_<id>`, `modifier_less_<id>`, `modifier_confirm`,
 * `modifier_cancel`.
 */
@Composable
internal fun ModifierDialog(
    item: MenuItem,
    groups: List<ModifierGroup>,
    onConfirm: (List<Long>) -> Unit,
    onCancel: () -> Unit,
    modifier: Modifier = Modifier,
    forWeight: Boolean = false,
    changes: CartLine? = null,
) {
    val c = PiliTheme.colors
    val d = PiliTheme.dimens
    var picks by remember(item.id, changes?.id) { mutableStateOf(ModifierPicks.of(changes, groups, forWeight)) }
    val valid = picks.isValid(groups)
    Box(modifier.fillMaxSize().testTag("modifier_dialog")) {
        PiliDialog(
            title = if (changes != null && changes.quantity > 1) "${changes.quantity} × ${item.name}" else item.name,
            onDismissRequest = onCancel,
            maxWidth = DialogMaxWidth,
            actions = {
                PiliButton(
                    text = vueText("back"),
                    onClick = onCancel,
                    variant = PiliButtonVariant.Secondary,
                    modifier = Modifier.testTag("modifier_cancel"),
                )
                PiliButton(
                    text =
                        if (changes != null) {
                            uiText(
                                R.string.ui_order_line_edit,
                            )
                        } else {
                            vueText(if (forWeight) "modifier_weigh" else "modifier_add")
                        },
                    onClick = { if (valid) onConfirm(picks.ids) },
                    enabled = valid,
                    modifier = Modifier.testTag("modifier_confirm"),
                )
            },
        ) {
            Text(
                if (forWeight) vueText("modifier_per_kilo", "price" to formatCents(item.priceCents)) else formatEuro(item.priceCents),
                style = PiliTheme.typography.figure,
                color = c.textSecondary,
            )
            Column(
                modifier = Modifier.fillMaxWidth().heightIn(max = GroupsMaxHeight).verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(d.spaceMd),
            ) {
                groups.forEach { group ->
                    GroupSection(group, picks, { picks = picks.tap(group, it) }, { picks = picks.removeOne(it) })
                }
            }
        }
    }
}

@Composable
private fun GroupSection(
    group: ModifierGroup,
    picks: ModifierPicks,
    onTap: (Long) -> Unit,
    onLess: (Long) -> Unit,
) {
    val c = PiliTheme.colors
    val d = PiliTheme.dimens
    val t = PiliTheme.typography
    Column(Modifier.fillMaxWidth().testTag("modifier_group_${group.id}"), verticalArrangement = Arrangement.spacedBy(d.spaceSm)) {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.Bottom) {
            Text(group.name, style = t.body.copy(fontWeight = t.weightBold), color = c.textPrimary)
            Text(
                ruleText(group) + if (picks.repeats(group) && group.max != null) " · ${picks.countIn(group)} / ${group.max}" else "",
                style = t.body.copy(fontSize = t.sizeSm),
                color = c.textSecondary,
                modifier = Modifier.testTag("modifier_group_${group.id}_rule"),
            )
        }
        group.options.chunked(OPTIONS_PER_ROW).forEach { row ->
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(d.spaceSm)) {
                row.forEach { option ->
                    val count = picks.of(option.id)
                    Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                        OptionButton(option, count, { onTap(option.id) }, Modifier.weight(1f))
                        if (count > 0 && picks.repeats(group)) LessButton(option) { onLess(option.id) }
                    }
                }
                repeat(OPTIONS_PER_ROW - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
}

@Composable
private fun OptionButton(
    option: ProductOption,
    count: Int,
    onClick: () -> Unit,
    modifier: Modifier,
) {
    val c = PiliTheme.colors
    val d = PiliTheme.dimens
    val t = PiliTheme.typography
    val picked = count > 0
    val source = remember { MutableInteractionSource() }
    val shape = RoundedCornerShape(d.radiusMd)
    val fill = if (picked) c.accentPrimary.copy(alpha = PICKED_ALPHA).compositeOver(c.bgSurface) else c.bgSurface
    val price = formatEuro(option.priceCents)
    Column(
        modifier =
            modifier
                .heightIn(min = OptionMinHeight)
                .tapScale(source)
                .clip(shape)
                .background(fill)
                .border(2.dp, if (picked) c.accentPrimary else c.border, shape)
                .clickable(interactionSource = source, indication = null, role = Role.Checkbox, onClick = onClick)
                .semantics { selected = picked }
                .padding(horizontal = 14.dp, vertical = d.spaceSm)
                .testTag("modifier_option_${option.id}"),
        verticalArrangement = Arrangement.spacedBy(2.dp, Alignment.CenterVertically),
    ) {
        Text(if (count > 1) "$count× ${option.name}" else option.name, style = t.body, color = c.textPrimary)
        if (option.priceCents > 0L) {
            Text("+$price", style = t.figure.copy(fontSize = t.sizeSm), color = c.textSecondary)
        }
        if (option.allergens.isNotEmpty()) AllergenBadges(option.allergens)
    }
}

/** The − of an option that can be picked several times: one less. */
@Composable
private fun LessButton(
    option: ProductOption,
    onClick: () -> Unit,
) {
    val c = PiliTheme.colors
    val d = PiliTheme.dimens
    val source = remember { MutableInteractionSource() }
    val label = uiText(R.string.ui_order_modifier_less, "name" to option.name)
    Box(
        Modifier
            .size(width = LessWidth, height = OptionMinHeight)
            .tapScale(source)
            .clip(RoundedCornerShape(d.radiusMd))
            .background(c.bgSurface)
            .clickable(interactionSource = source, indication = null, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = label }
            .testTag("modifier_less_${option.id}"),
        contentAlignment = Alignment.Center,
    ) {
        Text("\u2212", style = PiliTheme.typography.body.copy(fontSize = PiliTheme.typography.sizeLg), color = c.textPrimary)
    }
}
