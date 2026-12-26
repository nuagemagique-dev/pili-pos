package dev.nuagemagique.pilipos.ui.feedback

import dev.nuagemagique.pilipos.feature.webshop.WebshopRules
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.map
import uniffi.pos_ffi.WebshopOrderSummary
import java.time.Instant

/** The chime repeats at this interval while an online order waits for its answer, in milliseconds. */
internal const val WAITING_CHIME_EVERY_MS: Long = 10_000L

/** With nobody logged in, an order rings for this long after it came in: a closed restaurant does not ring all night. */
internal const val UNATTENDED_RING_MINUTES: Long = 10L

/** How often the age of the waiting orders is looked at again, in milliseconds (`LATE_CLOCK_TICK_MS` of `webshopOrders.ts`). */
internal const val LATE_TICK_MS: Long = 5_000L

/** The number of late, or unanswered, online orders at one moment. */
internal data class LateSample(
    val count: Int,
    val nowMs: Long,
)

/** The orders that waited for [WebshopRules] "late" (5 minutes, 2 on a platform) or more without an answer at [now]. */
internal fun lateOrderCount(
    orders: List<WebshopOrderSummary>,
    now: Instant,
): Int = orders.count { WebshopRules.isLate(it, now) }

/** The orders that ring at [now]: every unanswered one; with nobody logged in (not [attended]) the recent ones only. */
internal fun ringingOrderCount(
    orders: List<WebshopOrderSummary>,
    now: Instant,
    attended: Boolean,
): Int =
    orders.count { order ->
        val waited = WebshopRules.waitingMinutes(order, now)
        WebshopRules.canReject(order) && (attended || (waited != null && waited < UNATTENDED_RING_MINUTES))
    }

/**
 * True when the chime sounds: some order waits ([count] above 0) and either no chime sounded since the first one came
 * ([lastChimeAtMs] null) or the last one is [WAITING_CHIME_EVERY_MS] old.
 */
internal fun chimeDue(
    count: Int,
    lastChimeAtMs: Long?,
    nowMs: Long,
): Boolean = count > 0 && (lastChimeAtMs == null || nowMs - lastChimeAtMs >= WAITING_CHIME_EVERY_MS)

/** True for an order that is not answered yet: it may become late, so the clock has to run. */
private fun mayBecomeLate(order: WebshopOrderSummary): Boolean = WebshopRules.canReject(order)

/**
 * The [count] of [orders] (the late ones by default), looked at again every [tickMs] while an unanswered order exists (an idle board runs
 * no clock). Each tick emits, even when the count did not change: the chime repeats on the ticks.
 */
@OptIn(ExperimentalCoroutinesApi::class)
internal fun lateSamples(
    orders: Flow<List<WebshopOrderSummary>>,
    now: () -> Instant,
    tickMs: Long = LATE_TICK_MS,
    count: (List<WebshopOrderSummary>, Instant) -> Int = ::lateOrderCount,
): Flow<LateSample> =
    orders.flatMapLatest { list ->
        flow {
            if (list.none(::mayBecomeLate)) {
                emit(LateSample(0, now().toEpochMilli()))
            } else {
                while (true) {
                    val at = now()
                    emit(LateSample(count(list, at), at.toEpochMilli()))
                    delay(tickMs)
                }
            }
        }
    }

/** The late count alone, for the banner (it changes rarely). */
internal fun lateCounts(
    orders: Flow<List<WebshopOrderSummary>>,
    now: () -> Instant,
    tickMs: Long = LATE_TICK_MS,
): Flow<Int> = lateSamples(orders, now, tickMs).map { it.count }.distinctUntilChanged()

/**
 * Plays [player] when the chime is due (see [chimeDue]): at once when an order comes in, then every
 * [WAITING_CHIME_EVERY_MS] until every order is answered; it starts over with the next one.
 */
internal suspend fun playWaitingChime(
    samples: Flow<LateSample>,
    player: OrderChimePlayer,
) {
    var last: Long? = null
    samples.collect { sample ->
        if (sample.count == 0) {
            last = null
        } else if (chimeDue(sample.count, last, sample.nowMs)) {
            player.play()
            last = sample.nowMs
        }
    }
}
