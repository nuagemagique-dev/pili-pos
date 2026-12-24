package dev.nuagemagique.pilipos.waiter.feature

import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.Samples
import dev.nuagemagique.pilipos.waiter.data.MenuState
import dev.nuagemagique.pilipos.waiter.feature.menu.NOTE_MAX
import dev.nuagemagique.pilipos.waiter.feature.menu.OptionPicks
import dev.nuagemagique.pilipos.waiter.feature.menu.hasQuickNote
import dev.nuagemagique.pilipos.waiter.feature.menu.printableNote
import dev.nuagemagique.pilipos.waiter.feature.menu.searchMenu
import dev.nuagemagique.pilipos.waiter.feature.menu.toggleQuickNote
import dev.nuagemagique.pilipos.waiter.i18n.ErrorTextIds
import dev.nuagemagique.pilipos.waiter.i18n.UiText
import dev.nuagemagique.pilipos.waiter.i18n.errorText
import dev.nuagemagique.pilipos.waiter.ui.format.formatEuro
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class MenuLogicTest {
    private val menu = MenuState(Samples.menu())
    private val bento = OptionPicks(menu.entries.getValue(200))

    @Test
    fun `the group that needs a choice comes first and holds the button back`() {
        assertEquals(listOf(Samples.sauce, Samples.extras), bento.groups)
        assertFalse(bento.isComplete)
        assertTrue(bento.tapped(Samples.sauce, 11).isComplete)
    }

    @Test
    fun `a single choice moves and stays`() {
        val first = bento.tapped(Samples.sauce, 11)
        val other = first.tapped(Samples.sauce, 12)
        assertEquals(mapOf(12L to 1), other.counts)
        assertSame(other, other.tapped(Samples.sauce, 12))
    }

    @Test
    fun `extras stop at their maximum and go to the core one by one`() {
        val full =
            bento
                .tapped(Samples.sauce, 11)
                .tapped(Samples.extras, 21)
                .tapped(Samples.extras, 21)
                .tapped(Samples.extras, 22)
        assertEquals(2, full.countOf(21))
        assertEquals(0, full.countOf(22))
        assertEquals(listOf(21L, 21L, 11L), full.withQuantity(3).line().optionIds)
        assertEquals(3, full.withQuantity(3).line().quantity)
        assertEquals(1, full.oneLess(21).countOf(21))
    }

    @Test
    fun `a search finds codes first, then names without accents`() {
        fun codes(query: String) = searchMenu(menu.entries.values, query).map { it.product.code }
        assertEquals(listOf("M1", "M10", "M11", "M12", "M13", "M14"), codes("m1"))
        assertEquals(listOf("M3"), codes("SESAME"))
        assertEquals(emptyList<String>(), codes("  "))
    }

    @Test
    fun `quick notes come and go`() {
        val note = toggleQuickNote("", "Sans wasabi")
        assertEquals("Sans wasabi, Allergie", toggleQuickNote(note, "Allergie"))
        assertTrue(hasQuickNote("sans WASABI, x", "Sans wasabi"))
        assertEquals("", toggleQuickNote(note, "Sans wasabi"))
        assertEquals("x".repeat(NOTE_MAX), toggleQuickNote("x".repeat(NOTE_MAX), "Allergie"))
    }

    @Test
    fun `a note keeps only what the kitchen printer prints`() {
        assertEquals("Épicé é€" to false, printableNote("Épicé é€"))
        assertEquals("pas " to true, printableNote("pas 辣"))
    }

    @Test
    fun `amounts read as on the till`() {
        assertEquals("41,30\u00A0€", formatEuro(4130))
        assertEquals("1\u202F234,05\u00A0€", formatEuro(123405))
        assertEquals("-0,05\u00A0€", formatEuro(-5))
    }

    @Test
    fun `every error has a text, and a broken one falls back`() {
        assertTrue(ErrorTextIds.isNotEmpty())
        val amount = errorText(Samples.error("amount_changed", "amount" to "4910"))
        assertEquals(UiText(R.string.hh_err_amount_changed, "49,10\u00A0€"), amount)
        assertEquals(UiText(R.string.hh_err_internal), errorText(Samples.error("amount_changed")))
        assertEquals(UiText(R.string.hh_err_internal), errorText(Samples.error("never_heard_of")))
    }
}
