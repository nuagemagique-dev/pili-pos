package dev.nuagemagique.pilipos.handheld

import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import java.io.File

/** The resources of the page are the `hht_*` rows of the shared string table. */
@RunWith(RobolectricTestRunner::class)
class HandheldStringsTest {
    private val table = File(System.getProperty("piliRepoRoot"), "docs/internal/design/waiter-handheld/strings.csv")

    @Test
    fun theResourcesAreTheRowsOfTheTable() {
        val catalog = I18nTestSupport.catalog()
        val rows = table.readLines().filter { it.startsWith("hht_") }.map(::cells)
        val used = rows.filter { it.first() !in NOT_ON_THE_PAGE }
        assertTrue(used.size > 40)
        for (row in used) {
            val id =
                R.string::class.java
                    .getField(row.first())
                    .getInt(null)
            val shown = listOf(AppLanguage.FR, AppLanguage.EN, AppLanguage.ZH).map { catalog.text(id, it) }
            assertEquals(row.first(), row.drop(1), shown)
        }
    }

    /** The cells of one line: quotes surround a cell with a comma, no cell holds a line break. */
    private fun cells(line: String): List<String> =
        Regex("""(?:^|,)(?:"((?:[^"]|"")*)"|([^,]*))""").findAll(line).map { it.groupValues[1].ifEmpty { it.groupValues[2] } }.toList()

    private companion object {
        /** The status does not carry the open payments yet, so the page has no line for them. */
        val NOT_ON_THE_PAGE = setOf("hht_payment_open")
    }
}
