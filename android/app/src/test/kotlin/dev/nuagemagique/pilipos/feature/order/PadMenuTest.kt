package dev.nuagemagique.pilipos.feature.order

import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** The rules of the menu beside the open code pad: which category a letter stands for, the tiles, the titles. */
class PadMenuTest {
    private val demo = DemoMenu()

    private fun named(items: List<uniffi.pos_ffi.MenuItem> = demo.items) =
        letterCategories(items, demo.categories).mapValues { it.value.nameFr }

    @Test
    fun eachLetterStandsForTheCategoryWithTheMostOfItsCodes() {
        assertEquals(
            mapOf(
                "A" to "Sushi", "B" to "Maki", "C" to "Gunkan", "D" to "Spring roll", "E" to "California roll", "F" to "Temaki",
                "G" to "Spécial roll", "H" to "Chirashi", "I" to "Sashimi", "K" to "Tokyo hot", "M" to "Menu plateau", "R" to "Poke bowl",
            ),
            named().toSortedMap(),
        )
        assertEquals(codeLetters(demo.items), named().keys.sorted())
    }

    @Test
    fun aTieGoesToTheFirstCategoryInDisplayOrder() {
        val categories = listOf(category(7, "Vins"), category(3, "Viandes"))
        val items = listOf(menuItem(1, 3, "Boeuf", code = "V1"), menuItem(2, 7, "Rouge", code = "v 2"))

        assertEquals("Vins", letterCategories(items, categories).getValue("V").name)
        assertEquals("Viandes", letterCategories(items, categories.reversed()).getValue("V").name)
    }

    @Test
    fun aLetterThatStartsNoCodeACodeInDigitsAndAHiddenCategoryNameNothing() {
        val categories = listOf(category(1, "Plats"))
        val items = listOf(menuItem(1, 1, "Riz", code = "12B"), menuItem(2, 1, "Thé"), menuItem(3, 99, "Caché", code = "Z1"))

        assertEquals(emptyMap<String, Any>(), letterCategories(items, categories))
        assertEquals(CategorySummary(null, 2), categorySummary(items, 1))
    }

    @Test
    fun aTileSaysTheUsualLetterOfItsCategoryAndItsProducts() {
        fun summary(name: String) = categorySummary(demo.items, demo.category(name).id)

        assertEquals(CategorySummary("A", 18), summary("Sushi"))
        assertEquals(CategorySummary("D", 5), summary("Boisson"))
        assertEquals(CategorySummary("K", 12), summary("Accompagnement"))
        assertEquals(CategorySummary("D", 1), summary("Dessert"))
    }

    @Test
    fun theResultsAreCutByCategoryInDisplayOrderOnlyWhenThereAreSeveral() {
        val d = resultSections(searchByCode(demo.items, "D"), demo.categories).orEmpty()

        assertEquals(listOf("Spring roll", "Boisson", "Dessert"), d.map { it.category.nameFr })
        assertEquals(listOf(9, 5, 1), d.map { it.items.size })
        assertEquals(listOf("D1", "D2", "D3"), d.first().items.take(3).map { it.code })
        assertNull(resultSections(searchByCode(demo.items, "A"), demo.categories))
        // A product without a category on screen: no title rather than a product left out.
        assertNull(resultSections(searchByCode(demo.items, "D"), demo.categories.filter { it.nameFr != "Dessert" }))
    }

    @Test
    fun theKeysTakeTheRoomThereIsAndStayPlainWhenItIsTooLittle() {
        assertEquals(92.dp, namedKeyHeight(12, 500.dp, 8.dp))
        assertEquals(80.dp, namedKeyHeight(12, 344.dp, 8.dp))
        assertNull("too low", namedKeyHeight(12, 320.dp, 8.dp))
        assertNull("too many letters", namedKeyHeight(13, 900.dp, 8.dp))
        assertNull("no letter", namedKeyHeight(0, 900.dp, 8.dp))
    }

    @Test
    fun aNameTooLongForItsKeyKeepsItsFirstWords() {
        fun upTo(n: Int): (String) -> Boolean = { it.length <= n }

        assertEquals("California roll", shortenedName("California roll", upTo(15)))
        assertEquals("Assortiments", shortenedName("Assortiments de makis", upTo(16)))
        assertEquals("Menu", shortenedName("Menu plateau", upTo(10)))
        assertEquals("Accompagnement", shortenedName("Accompagnement", upTo(4)))
    }

    @Test
    fun theWholeMenuIsAViewOfTheOpenPadOnly() {
        val categories = listOf(category(4, "Sushi"))

        assertEquals(WHOLE_MENU_TAB, defaultTab(categories, 0, padOpen = true))
        assertEquals(FAVOURITES_TAB, defaultTab(categories, 2, padOpen = true))
        assertEquals(WHOLE_MENU_TAB, keepTab(WHOLE_MENU_TAB, categories, 2, padOpen = true))
        assertEquals(WHOLE_MENU_TAB, keepTab(FAVOURITES_TAB, categories, 0, padOpen = true))
        assertEquals(4L, keepTab(4L, categories, 2, padOpen = true))
        assertEquals(FAVOURITES_TAB, keepTab(WHOLE_MENU_TAB, categories, 2))
        assertEquals(4L, keepTab(WHOLE_MENU_TAB, categories, 0))
    }
}
