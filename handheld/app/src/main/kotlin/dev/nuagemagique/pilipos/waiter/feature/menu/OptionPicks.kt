package dev.nuagemagique.pilipos.waiter.feature.menu

import dev.nuagemagique.pilipos.waiter.core.NewLine
import dev.nuagemagique.pilipos.waiter.core.OptionGroup
import dev.nuagemagique.pilipos.waiter.data.MenuEntry

/** The most of one article in a line, as on the till. */
private const val MAX_QUANTITY = 99

/** What is chosen so far for a product with options: the rules of `ModifierPicks` of the till app. */
data class OptionPicks(
    val entry: MenuEntry,
    /** How often each option is chosen, by its id. */
    val counts: Map<Long, Int> = emptyMap(),
    val quantity: Int = 1,
) {
    /** The groups that need a choice come first. */
    val groups: List<OptionGroup> = entry.product.groups.sortedByDescending { it.min > 0 }

    fun countOf(optionId: Long): Int = counts[optionId] ?: 0

    fun chosenIn(group: OptionGroup): Int = group.options.sumOf { countOf(it.id) }

    /** Choices still to make in [group]. */
    fun missingIn(group: OptionGroup): Int = (group.min.toInt() - chosenIn(group)).coerceAtLeast(0)

    val isComplete: Boolean get() = groups.all { missingIn(it) == 0 }

    /** A tap on an option: the only choice of the group moves, else one more up to the maximum. */
    fun tapped(
        group: OptionGroup,
        optionId: Long,
    ): OptionPicks {
        val others = counts - group.options.map { it.id }.toSet()
        val max = group.max
        return when {
            max == 1L && countOf(optionId) == 0 -> copy(counts = others + (optionId to 1))
            // A second tap takes the only choice back, unless the group needs it.
            max == 1L -> if (group.min == 0L) copy(counts = others) else this
            max != null && chosenIn(group) >= max -> this
            else -> copy(counts = counts + (optionId to countOf(optionId) + 1))
        }
    }

    fun oneLess(optionId: Long): OptionPicks {
        val left = countOf(optionId) - 1
        return copy(counts = if (left > 0) counts + (optionId to left) else counts - optionId)
    }

    fun withQuantity(wanted: Int): OptionPicks = copy(quantity = wanted.coerceIn(1, MAX_QUANTITY))

    fun line(): NewLine =
        NewLine(
            productId = entry.product.id,
            quantity = quantity,
            optionIds = entry.product.groups.flatMap { group -> group.options.flatMap { o -> List(countOf(o.id)) { o.id } } },
            note = null,
        )
}
