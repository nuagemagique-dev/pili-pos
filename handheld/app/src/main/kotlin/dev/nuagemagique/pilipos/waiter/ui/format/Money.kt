package dev.nuagemagique.pilipos.waiter.ui.format

/** Narrow no-break space (U+202F), the digit grouping of fr-BE. */
private const val GROUP_SEPARATOR = "\u202F"
private const val GROUP_SIZE = 3
private const val CENTS_PER_EURO = 100uL
private const val FRACTION_DIGITS = 2

/**
 * [cents] as euros in the fr-BE style, `4130` gives `41,30 €` with a no-break space. The same text as `formatCents` of
 * the till app. Display only: no amount is computed in Kotlin.
 */
fun formatEuro(cents: Long): String {
    // Two's complement negation on the unsigned reading: exact for every Long.
    val magnitude: ULong = if (cents < 0L) 0uL - cents.toULong() else cents.toULong() // money-format-only
    val euros =
        (magnitude / CENTS_PER_EURO) // money-format-only
            .toString()
            .reversed()
            .chunked(GROUP_SIZE)
            .joinToString(GROUP_SEPARATOR)
            .reversed()
    val fraction = (magnitude % CENTS_PER_EURO).toString().padStart(FRACTION_DIGITS, '0') // money-format-only
    return (if (cents < 0L) "-" else "") + euros + "," + fraction + "\u00A0€"
}
