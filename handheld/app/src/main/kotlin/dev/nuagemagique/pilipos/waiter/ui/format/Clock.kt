package dev.nuagemagique.pilipos.waiter.ui.format

import java.time.DateTimeException
import java.time.Duration
import java.time.Instant
import java.time.LocalTime
import java.time.OffsetDateTime
import java.time.ZoneId
import java.time.format.DateTimeFormatter

private val HourMinute = DateTimeFormatter.ofPattern("HH:mm")
private val DayHourMinute = DateTimeFormatter.ofPattern("dd/MM HH:mm")

/** The time now, `19:44`. */
fun clockNow(): String = LocalTime.now().format(HourMinute)

/** The time of an RFC 3339 [timestamp] on this device, with the day when it is not today. Empty when unreadable. */
fun clockOf(timestamp: String): String = instantOf(timestamp)?.let(::clockOf).orEmpty()

/** The time of [instant] on this device, with the day when it is not today. */
fun clockOf(instant: Instant): String {
    val local = instant.atZone(ZoneId.systemDefault())
    val today = local.toLocalDate() == Instant.now().atZone(ZoneId.systemDefault()).toLocalDate()
    return local.format(if (today) HourMinute else DayHourMinute)
}

/** Whole minutes since an RFC 3339 [timestamp], null when unreadable or in the future. */
fun minutesSince(
    timestamp: String,
    now: Instant = Instant.now(),
): Long? = instantOf(timestamp)?.let { Duration.between(it, now).toMinutes() }?.takeIf { it >= 0 }

private fun instantOf(timestamp: String): Instant? =
    try {
        OffsetDateTime.parse(timestamp).toInstant()
    } catch (_: DateTimeException) {
        null
    }
