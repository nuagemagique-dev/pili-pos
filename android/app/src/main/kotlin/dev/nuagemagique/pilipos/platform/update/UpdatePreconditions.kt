package dev.nuagemagique.pilipos.platform.update

import dev.nuagemagique.pilipos.engine.EngineGateway
import kotlinx.coroutines.CancellationException
import timber.log.Timber
import uniffi.pos_ffi.PosEngineInterface
import uniffi.pos_ffi.UserRole
import javax.inject.Inject
import javax.inject.Singleton

/** The open orders and takeaways that hold at least one item, each id once. */
internal suspend fun openOrdersWithItems(engine: PosEngineInterface): List<Long> {
    val ids = engine.listOpenOrders().map { it.id } + engine.listOpenTakeaways().map { it.orderId }
    return ids.distinct().filter { engine.listOrderLines(it).isNotEmpty() }
}

/**
 * What must hold before the till is closed for an update (PD213, PD214). Every answer comes from the engine
 * through [EngineGateway.call]; nothing is computed on amounts and nothing is signed.
 *
 * [check] returns the failures, empty when the update may go on:
 * - the current user is an administrator ([PreconditionFailure.NOT_MANAGER]; when it is not, no other check
 *   is made, the screen says only that);
 * - no order and no takeaway holds an item; an order opened and left empty does not count ([PreconditionFailure.OPEN_ORDER]);
 * - `needsZReport()` is false ([PreconditionFailure.Z_DUE]);
 * - the newest Z report exists, unless the till has no fiscal event at all, and every fiscal event newer than
 *   it (among the last 200) is a clock-in or clock-out ([PRESENCE_TYPES], [PreconditionFailure.Z_NOT_DONE]),
 *   apart from the paired `R` event right after the Z's event id ([Z_PAIR_TYPE]);
 * - an engine that is not ready or does not answer is [PreconditionFailure.ENGINE_NOT_READY].
 */
@Singleton
class UpdatePreconditions
    @Inject
    constructor(
        private val gateway: EngineGateway,
    ) {
        /** The failures, in a fixed order; never throws apart from the cancellation of the caller. */
        suspend fun check(): List<PreconditionFailure> =
            try {
                gateway.call { engine -> evaluate(engine) }
            } catch (e: CancellationException) {
                throw e
            } catch (
                @Suppress("TooGenericExceptionCaught") e: Exception,
            ) {
                Timber.w(e, "UpdatePreconditions: the engine did not answer")
                listOf(PreconditionFailure.ENGINE_NOT_READY)
            }

        private suspend fun evaluate(engine: PosEngineInterface): List<PreconditionFailure> {
            if (engine.getCurrentUser()?.role != UserRole.ADMIN) return listOf(PreconditionFailure.NOT_MANAGER)
            val failures = mutableListOf<PreconditionFailure>()
            if (openOrdersWithItems(engine).isNotEmpty()) failures += PreconditionFailure.OPEN_ORDER
            if (engine.needsZReport()) failures += PreconditionFailure.Z_DUE
            if (!zIsDone(engine)) failures += PreconditionFailure.Z_NOT_DONE
            return failures
        }

        /** True when the till has no fiscal event, or the newest Z is followed by presence events only. */
        private suspend fun zIsDone(engine: PosEngineInterface): Boolean {
            val newest = engine.listZReports().maxByOrNull { it.sequenceNumber }
            val after = newest?.fiscalEventId
            return when {
                newest == null -> engine.listFiscalEvents(1).isEmpty()
                after == null -> false
                else ->
                    engine
                        .listFiscalEvents(RECENT_EVENTS)
                        .filter { it.id > after && !(it.id == after + 1 && it.eventType == Z_PAIR_TYPE) }
                        .all { it.eventType in PRESENCE_TYPES }
            }
        }

        companion object {
            /**
             * The fiscal event types (`FiscalEventSummary.eventType`) that may follow the last Z report: the work-in
             * and work-out events, which are the Social events, label `S`. Sources in `crates/pos-fiscal`:
             * `src/response_check.rs:60-61` maps `signWorkIn` and `signWorkOut` to `EventLabel::S`;
             * `src/types.rs:42-51` defines the labels `N P F S I R C T`; `src/archive.rs:57` stores the label as
             * the `event_type` column that `list_fiscal_events` returns. In training mode every event is `T`
             * (`src/types.rs:53-59`), so a training clock-in is not a presence event here: the check stays strict.
             */
            val PRESENCE_TYPES: Set<String> = setOf("S")

            /**
             * The label of the second event of a Z: the engine signs the turnover Z and the user Z in one operation
             * (`crates/pos-engine/src/commands/report.rs`, M184), two `R` events with consecutive ids, and
             * `z_reports.fiscal_event_id` keeps only the first one (`commands/signing.rs`, `event_ids[0]`). The `R`
             * that follows directly after that id belongs to the same Z and is not a sale.
             */
            const val Z_PAIR_TYPE: String = "R"

            /** How many recent fiscal events are read to look for anything after the Z report. */
            const val RECENT_EVENTS: Long = 200
        }
    }
