package dev.nuagemagique.pilipos.feature.reports

import dev.nuagemagique.pilipos.ui.components.AmountEntryState
import dev.nuagemagique.pilipos.ui.format.PosDateTime
import uniffi.pos_ffi.CashPosition
import uniffi.pos_ffi.SalesReport
import uniffi.pos_ffi.ZReportSummary

/** The steps of "Fermer la journée", in their order. */
internal enum class DayStep {
    /** Orders not paid yet and card payments without a sale. */
    ORDERS,

    /** The drawer count (M133), beside what should be there. */
    DRAWER,

    /** Who is still on shift. */
    STAFF,

    /** The Z, with the figures of the day. */
    Z,
}

/** Which guided flow is on screen. */
internal enum class DayFlowKind {
    /** "Ouvrir la journée": the count of the starting cash, nothing else. */
    OPEN,

    /** "Fermer la journée": every [DayStep]. */
    CLOSE,
}

/** An employee whose shift is still open. */
internal data class OnShift(
    val insz: String,
    val name: String,
    /** UTC, as the engine lists it. */
    val since: String,
    /** The operator: their own shift ends with "Fin de service", after the Z. */
    val self: Boolean,
)

/** The drawer step: what the engine expects, what is being typed and what was signed. */
internal data class DrawerCount(
    /** What the drawer should hold; null while it is read or when the till did not answer. */
    val position: CashPosition? = null,
    val entry: AmountEntryState = AmountEntryState(),
    /** "Tiroir vide" was tapped: 0,00 EUR is meant, it is not an amount still to type. */
    val empty: Boolean = false,
    /** The amount signed during this flow, null until then. */
    val signedCents: Long? = null,
    /** The gap at the moment of the count, null without an expected amount. */
    val signedGapCents: Long? = null,
) {
    /** The amount on the pad, null while nothing is entered. */
    val enteredCents: Long? get() = entry.cents.takeIf { it > 0L || empty }

    /** Counted less expected: above zero there is too much; null while one of the two is unknown. */
    val gapCents: Long?
        get() {
            val counted = enteredCents ?: return null
            return position?.expectedCents?.let { counted - it }
        }
}

/** A guided flow of the day tab. The orders and the Z itself live in [DayState], which the tab already reads. */
internal data class DayFlow(
    val kind: DayFlowKind,
    val step: DayStep = if (kind == DayFlowKind.OPEN) DayStep.DRAWER else DayStep.ORDERS,
    /** The steps left with their work done; a skipped step is not here. */
    val done: Set<DayStep> = emptySet(),
    val drawer: DrawerCount = DrawerCount(),
    /** Null while they are read or when the till did not answer. */
    val onShift: List<OnShift>? = null,
    /** The sales of the booking period the Z closes; null when unknown. */
    val salesCents: Long? = null,
    /** A signature runs: every button waits for it. */
    val busy: Boolean = false,
    /** The report on screen before this flow: a Z counts as made here only when it is another one. */
    val reportBefore: ReportOutcome? = null,
) {
    /** The answer to the Z of this flow, null until it was asked. */
    fun zOutcome(day: DayState): ReportOutcome? = day.lastReport?.takeIf { it !== reportBefore && it.kind == ReportKind.Z }
}

/** What the day tab shows of the guided flows. */
internal data class DayFlowState(
    /** The flows are for managers: the engine keeps the count, the clock-outs and the Z for them. */
    val manager: Boolean = false,
    /** Offer "Ouvrir la journée": the drawer was not counted since the last Z and nothing was sold yet. */
    val offerOpening: Boolean = false,
    /** The flow on screen, or null. */
    val flow: DayFlow? = null,
)

/** What the figures of the engine mean for the guided flows; pure. */
internal object DayFlowRules {
    /** The sales of the booking period that is still open: what the next Z closes. */
    fun openSalesCents(report: SalesReport): Long = report.days.filter { it.open }.sumOf { it.totalCents }

    /**
     * True on a day that has not started: no count of the drawer since the last Z, and no sale on the [report] of the
     * business day. An unknown time counts as not counted, the offer blocks nothing.
     */
    fun offerOpening(
        position: CashPosition,
        lastZ: ZReportSummary?,
        report: SalesReport,
    ): Boolean {
        val counted = position.countedAt?.let(PosDateTime::parseTimestamp)
        val closed = lastZ?.createdAt?.let(PosDateTime::parseTimestamp)
        val countedToday = counted != null && (closed == null || counted.isAfter(closed))
        return !countedToday && report.ticketCount == 0L
    }
}
