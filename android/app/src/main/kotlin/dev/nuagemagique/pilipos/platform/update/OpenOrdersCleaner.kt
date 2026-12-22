package dev.nuagemagique.pilipos.platform.update

import dev.nuagemagique.pilipos.engine.EngineGateway
import dev.nuagemagique.pilipos.platform.audit.PlatformAudit
import kotlinx.coroutines.CancellationException
import timber.log.Timber
import uniffi.pos_ffi.LeaveReason
import uniffi.pos_ffi.PosEngineInterface
import uniffi.pos_ffi.UserRole
import javax.inject.Inject
import javax.inject.Singleton

/** What [OpenOrdersCleaner.clear] did: [cleared] orders are empty, [failed] ones still hold items. */
data class ClearResult(
    val cleared: Int,
    val failed: Int,
)

/**
 * Empties every open order so that an update can go on (the manager confirmed it on the screen). Each item is
 * removed the way the cart does it (`remove_order_line`, journalled as a correction), then the order is left, which
 * signs the corrections of a table (event P). Nothing is recorded as a sale or as an unpaid sale. An order the
 * engine refuses to empty (the card was charged, a payment is pending) stays open and counts as failed.
 *
 * One audit row, kind `update`: `orders_cleared` (`cleared`, `failed`).
 */
@Singleton
class OpenOrdersCleaner
    @Inject
    constructor(
        private val gateway: EngineGateway,
        private val audit: PlatformAudit,
    ) {
        /** Empties the open orders; never throws apart from the cancellation of the caller. */
        suspend fun clear(): ClearResult {
            val ids = attempt { gateway.call { engine -> if (isManager(engine)) openOrdersWithItems(engine) else emptyList() } }.orEmpty()
            val cleared = ids.count { empty(it) }
            val result = ClearResult(cleared = cleared, failed = ids.size - cleared)
            audit.append(
                UpdateVerifier.KIND,
                "orders_cleared",
                mapOf("cleared" to result.cleared.toString(), "failed" to result.failed.toString()),
            )
            return result
        }

        private suspend fun isManager(engine: PosEngineInterface): Boolean = engine.getCurrentUser()?.role == UserRole.ADMIN

        private suspend fun empty(orderId: Long): Boolean {
            val removed =
                attempt {
                    gateway.call { engine ->
                        // The paid options of a weighed bowl go with their bowl; the engine refuses them alone.
                        engine.listCartLines(orderId).filter { it.bowlLineId == null }.forEach { engine.removeOrderLine(it.id) }
                    }
                }
            // Left even after a refusal: the corrections already made are signed.
            val left = attempt { gateway.call { engine -> engine.leaveOrder(orderId, LeaveReason.NAVIGATE) } }
            return removed != null && left != null
        }

        private suspend fun <T> attempt(block: suspend () -> T): T? =
            try {
                block()
            } catch (e: CancellationException) {
                throw e
            } catch (
                @Suppress("TooGenericExceptionCaught") e: Exception,
            ) {
                Timber.w(e, "OpenOrdersCleaner: an order could not be emptied")
                null
            }
    }
