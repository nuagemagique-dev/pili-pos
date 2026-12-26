package dev.nuagemagique.pilipos.feature.order

import uniffi.pos_ffi.Category
import uniffi.pos_ffi.MenuItem

/*
 * The menu beside the open code pad (owner's choice of 2026-12-26): the letters of the pad carry the categories, so the
 * tabs go away. The centre shows the favourites, the products of the typed letter, or the whole menu as category tiles.
 * Everything is computed from the menu that was read: no category or letter is written here.
 */

/** The reserved id of "Toute la carte", held like [FAVOURITES_TAB] where a selected category is. Only while the pad is open. */
internal const val WHOLE_MENU_TAB: Long = -2L

/** The first letter of the code of a product, null when it has no code or one that starts with a digit. */
private fun MenuItem.codeLetter(): String? = normalizeCode(code.orEmpty()).take(1).takeIf { it.isNotEmpty() && it[0] in 'A'..'Z' }

/**
 * The category each letter key stands for: the one with the most products whose code starts with the letter, the first
 * in display order on a tie. [categories] are in display order. A letter that starts no code is absent.
 */
internal fun letterCategories(
    items: List<MenuItem>,
    categories: List<Category>,
): Map<String, Category> {
    val shown = categories.associateBy { it.id }
    val order = categories.withIndex().associate { (i, category) -> category.id to i }
    return items
        .filter { it.categoryId in shown }
        .groupBy { it.codeLetter() }
        .mapNotNull { (letter, found) ->
            val counts = found.groupingBy { it.categoryId }.eachCount()
            val best = counts.entries.minWith(compareBy({ -it.value }, { order.getValue(it.key) }))
            letter?.let { it to shown.getValue(best.key) }
        }.toMap()
}

/** What a tile of "Toute la carte" says of its category: the letter most of its codes start with, and its products. */
internal data class CategorySummary(
    val letter: String?,
    val dishes: Int,
)

/** The [CategorySummary] of the category [categoryId]; no letter when none of its products has a code with one. */
internal fun categorySummary(
    items: List<MenuItem>,
    categoryId: Long,
): CategorySummary {
    val own = items.filter { it.categoryId == categoryId }
    val letters = own.mapNotNull { it.codeLetter() }.groupingBy { it }.eachCount()
    return CategorySummary(letters.entries.minWithOrNull(compareBy({ -it.value }, { it.key }))?.key, own.size)
}

/** Products under the title of their category. */
internal data class MenuSection(
    val category: Category,
    val items: List<MenuItem>,
)

/**
 * The products a typed code found, cut by category in display order; each keeps the order of the search. Null when they
 * are all of one category (no title then) or when one of them has no category on screen.
 */
internal fun resultSections(
    results: List<MenuItem>,
    categories: List<Category>,
): List<MenuSection>? {
    val byCategory = results.groupBy { it.categoryId }
    val sections = categories.mapNotNull { category -> byCategory[category.id]?.let { MenuSection(category, it) } }
    return sections.takeIf { it.size > 1 && it.size == byCategory.size }
}
