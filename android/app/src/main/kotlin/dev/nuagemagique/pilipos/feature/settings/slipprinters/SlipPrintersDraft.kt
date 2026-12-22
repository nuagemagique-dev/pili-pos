package dev.nuagemagique.pilipos.feature.settings.slipprinters

import uniffi.pos_ffi.SlipLanguage
import uniffi.pos_ffi.SlipPrinter
import uniffi.pos_ffi.SlipPrinters
import uniffi.pos_ffi.SlipRoute

// The pure rules of the printers draft, the same as `ui/src/utils/slipPrinters.ts`. The engine checks the list again.

internal const val SLIP_PRINTERS_MAX = 8
internal const val PRINTER_NAME_MAX = 24
internal const val PRINTER_ADDRESS_MAX = 60

/** The usual roll, and the narrow one of the small printers. */
internal const val PAPER_WIDE = 80
internal const val PAPER_NARROW = 58

private val Address = Regex("""[^\s:]+(:\d{1,5})?""")

/** The name fits and no other printer (but [selfId]) has it. */
internal fun SlipPrinters.nameOk(
    name: String,
    selfId: Long? = null,
): Boolean {
    val wanted = name.trim()
    return wanted.isNotEmpty() &&
        wanted.length <= PRINTER_NAME_MAX &&
        printers.none { it.id != selfId && it.name.equals(wanted, ignoreCase = true) }
}

/** `host` or `host:port`, no space. */
internal fun printerAddressOk(address: String): Boolean = Address.matches(address.trim())

/** The next language of the slips, in the order a tap goes through them. */
internal fun SlipLanguage.next(): SlipLanguage =
    when (this) {
        SlipLanguage.BOTH -> SlipLanguage.CHINESE
        SlipLanguage.CHINESE -> SlipLanguage.TICKET
        SlipLanguage.TICKET -> SlipLanguage.BOTH
    }

/** A new printer at the end, 80 mm paper, slips in both languages. */
internal fun SlipPrinters.withPrinter(
    name: String,
    address: String,
): SlipPrinters {
    val id = (printers.maxOfOrNull { it.id } ?: 0L) + 1
    return copy(printers = printers + SlipPrinter(id, name.trim(), address.trim(), PAPER_WIDE, SlipLanguage.BOTH))
}

/** Without the printer and the routes to it: its products go to the first printer again. */
internal fun SlipPrinters.withoutPrinter(id: Long): SlipPrinters =
    SlipPrinters(
        printers = printers.filter { it.id != id },
        categories = categories.filter { it.printerId != id },
        products = products.filter { it.printerId != id },
    )

internal fun SlipPrinters.edited(
    id: Long,
    change: (SlipPrinter) -> SlipPrinter,
): SlipPrinters = copy(printers = printers.map { if (it.id == id) change(it) else it })

/** The routes with [id] sent to [printerId], or following the default again (null). */
internal fun List<SlipRoute>.withRoute(
    id: Long,
    printerId: Long?,
): List<SlipRoute> = filter { it.id != id } + listOfNotNull(printerId?.let { SlipRoute(id, it) })

/** The printer a route names, or null. */
internal fun List<SlipRoute>.routeOf(id: Long): Long? = firstOrNull { it.id == id }?.printerId

/** The printer that gets a category: its route, else the first of the list. */
internal fun SlipPrinters.categoryPrinter(id: Long): Long? = categories.routeOf(id) ?: printers.firstOrNull()?.id
