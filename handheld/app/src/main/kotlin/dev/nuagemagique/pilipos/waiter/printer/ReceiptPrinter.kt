package dev.nuagemagique.pilipos.waiter.printer

/** State of the built-in printer; [code] is the error of `pos-handheld` for the ones that cannot print. */
enum class PrinterState(
    val code: String?,
) {
    READY(null),
    NO_PAPER("print_no_paper"),
    COVER_OPEN("print_cover_open"),
    OVERHEATED("print_overheated"),
    UNAVAILABLE("print_unavailable"),
}

/** What became of the bytes given to the printer. */
enum class PrintOutcome {
    /** The printer says that the paper came out. */
    PRINTED,

    /** Nothing was sent to the printer. */
    NOTHING_SENT,

    /** Sent, but the printer never said how it ended: somebody has to look at the paper. */
    UNKNOWN,
}

/** The built-in printer of the device. */
interface ReceiptPrinter {
    suspend fun state(): PrinterState

    /** Prints ready ESC/POS [bytes]; they already hold the paper feed and the cut. */
    suspend fun print(bytes: ByteArray): PrintOutcome
}
