package dev.nuagemagique.pilipos.feature.order

import org.junit.Assert.assertEquals
import org.junit.Test

/** The rules of the search by name. */
class NameSearchTest {
    private val menu =
        listOf(
            menuItem(1, 1, "Sashimi Saumon", 100),
            menuItem(2, 1, "Maki Saumon", 100),
            menuItem(3, 1, "Maki Thon épicé", 100),
            menuItem(4, 1, "三文鱼寿司", 100).copy(nameFr = "Sushi Saumon"),
            menuItem(5, 1, "Bœuf fromage", 100),
        )

    private fun found(text: String) = searchByName(menu, text).map { it.id }

    @Test
    fun aNameIsComparedWithoutAccentsCaseOrPunctuation() {
        assertEquals("the glace l ete", foldName("Thé glacé (l'été)"))
        assertEquals("boeuf", foldName("Bœuf"))
    }

    @Test
    fun theKeysMakeWordsWithOneBlankBetweenThem() {
        assertEquals("MAK", typeNameKey("MA", "k"))
        assertEquals("", typeNameKey("", " "))
        assertEquals("MAKI ", typeNameKey("MAKI", " "))
        assertEquals("MAKI ", typeNameKey("MAKI ", " "))
        assertEquals("MAKI", typeNameKey("MAKI", "*"))
        assertEquals(NAME_SEARCH_MAX, typeNameKey("A".repeat(NAME_SEARCH_MAX), "B").length)
    }

    @Test
    fun aWordIsFoundByItsStartInTheOrderOfTheMenu() {
        assertEquals(listOf(1L, 2L, 4L), found("SAU"))
        assertEquals(emptyList<Long>(), found("AUMON"))
        assertEquals(emptyList<Long>(), found(""))
    }

    @Test
    fun everyTypedWordCountsAndTheNamesThatStartWithTheTextLead() {
        assertEquals(listOf(2L), found("MA SAU"))
        assertEquals(listOf(2L), found("SAU MA"))
        assertEquals(listOf(1L, 4L, 2L), found("S"))
    }

    @Test
    fun accentsAndTheFrenchNameAreFound() {
        assertEquals(listOf(3L), found("EPICE"))
        assertEquals(listOf(5L), found("BOEUF"))
        assertEquals(listOf(4L), found("SUSHI"))
    }
}
