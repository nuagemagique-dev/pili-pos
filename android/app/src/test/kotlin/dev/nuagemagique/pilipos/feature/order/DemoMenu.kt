package dev.nuagemagique.pilipos.feature.order

import dev.nuagemagique.pilipos.i18n.AppLanguage
import uniffi.pos_ffi.Category
import uniffi.pos_ffi.MenuItem

private const val CAT_FR = 0
private const val CAT_ZH = 1
private const val CAT_EN = 2
private const val COLOR = 3
private const val CODE = 4
private const val NAME_FR = 5
private const val NAME_ZH = 6
private const val NAME_EN = 7
private const val PRICE = 8

/** A whole sushi menu (19 categories, 168 products with their codes), as the engine answers it in [language]. */
internal class DemoMenu(
    language: AppLanguage = AppLanguage.FR,
) {
    private val rows =
        checkNotNull(DemoMenu::class.java.getResource("/demo_menu.tsv")).readText().lines()
            .filter { it.isNotBlank() && !it.startsWith("#") }
            .map { it.split("\t") }

    private fun List<String>.inLanguage(
        language: AppLanguage,
        fr: Int,
        zh: Int,
        en: Int,
    ) = when (language) {
        AppLanguage.ZH -> this[zh]
        AppLanguage.EN -> this[en]
        else -> this[fr]
    }.ifEmpty { this[fr] }

    val categories: List<Category> =
        rows.distinctBy { it[CAT_FR] }.mapIndexed { i, r ->
            category(
                i + 1L,
                r.inLanguage(language, CAT_FR, CAT_ZH, CAT_EN),
                nameFr = r[CAT_FR],
                nameZh = r[CAT_ZH].ifEmpty { null },
                color = r[COLOR],
            )
        }

    val items: List<MenuItem> =
        rows.mapIndexed { i, r ->
            menuItem(
                id = 100L + i,
                categoryId = categories.first { it.nameFr == r[CAT_FR] }.id,
                name = r.inLanguage(language, NAME_FR, NAME_ZH, NAME_EN),
                priceCents = r[PRICE].toLong(),
                code = r[CODE].ifEmpty { null },
                nameFr = r[NAME_FR],
                nameZh = r[NAME_ZH].ifEmpty { null },
            )
        }

    fun category(fr: String): Category = categories.first { it.nameFr == fr }

    fun of(fr: String): List<MenuItem> = items.filter { it.categoryId == category(fr).id }
}
