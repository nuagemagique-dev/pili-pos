package dev.nuagemagique.pilipos.waiter.ui.components

import org.junit.Assert.assertEquals
import org.junit.Test

class HyphenTest {
    /** [word] where a line holds [room] characters. */
    private fun broken(
        word: String,
        room: Int,
    ) = hyphenated(word) { it.length <= room }

    @Test
    fun `a word breaks between two syllables`() {
        assertEquals("Accompa-\ngnement", broken("Accompagnement", 9))
        assertEquals("Suppléments", broken("Suppléments", 11))
        assertEquals("Califor-\nnia", broken("California", 8))
        assertEquals("Chira-\nshi", broken("Chirashi", 7))
    }

    @Test
    fun `a word may need more than one hyphen`() {
        val pieces = broken("Accompagnements", 6).split("-\n")
        assertEquals("Accompagnements", pieces.joinToString(""))
        assertEquals(true, pieces.size > 2 && pieces.all { it.length <= 6 })
    }

    @Test
    fun `without a syllable it breaks where it fits`() = assertEquals("BCD-\nFGH", broken("BCDFGH", 4))

    @Test
    fun `Chinese and what has no room stay as they are`() {
        assertEquals("寿司拼盘套餐", broken("寿司拼盘套餐", 2))
        assertEquals("Maki", broken("Maki", 1))
    }
}
