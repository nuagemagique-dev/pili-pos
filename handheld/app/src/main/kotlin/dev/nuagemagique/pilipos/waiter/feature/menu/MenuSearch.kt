package dev.nuagemagique.pilipos.waiter.feature.menu

import dev.nuagemagique.pilipos.waiter.data.MenuEntry
import java.text.Normalizer
import java.util.Locale

private val Accents = Regex("\\p{Mn}+")

/** Small letters without accents: `Épicé` and `epice` are the same. */
internal fun foldedText(text: String): String =
    Normalizer.normalize(text.trim().lowercase(Locale.ROOT), Normalizer.Form.NFD).replace(Accents, "")

/** Products whose code starts with [query] first, then those with it in one of their names. */
internal fun searchMenu(
    entries: Collection<MenuEntry>,
    query: String,
): List<MenuEntry> {
    val wanted = foldedText(query)
    if (wanted.isEmpty()) return emptyList()
    val (byCode, others) = entries.partition { foldedText(it.product.code.orEmpty()).startsWith(wanted) }
    val byName =
        others.filter { entry ->
            val names = entry.product.names
            listOfNotNull(names.name, names.fr, names.zh).any { foldedText(it).contains(wanted) }
        }
    return byCode + byName
}
