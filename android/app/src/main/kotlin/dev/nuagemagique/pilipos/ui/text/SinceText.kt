package dev.nuagemagique.pilipos.ui.text

import androidx.compose.runtime.Composable
import androidx.compose.runtime.staticCompositionLocalOf
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.ui.format.PosDateTime
import java.time.Instant

/** The moment "today" is read from in [sinceText]; the real time unless a test or a golden provides a fixed one. */
internal val LocalSinceNow = staticCompositionLocalOf<() -> Instant> { Instant::now }

/**
 * Since when a shift runs: "19:58" when it began today (Belgian time), else with its date, "le 18/12 à 19:58", so a shift
 * nobody ended is seen at once. [iso] is a backend timestamp, shown as it is when it does not parse.
 */
@Composable
internal fun sinceText(iso: String): String {
    val since = PosDateTime.parseTimestamp(iso) ?: return iso
    val time = PosDateTime.formatTime(since)
    val today = PosDateTime.formatDate(since) == PosDateTime.formatDate(LocalSinceNow.current())
    return if (today) {
        time
    } else {
        uiText(R.string.ui_since_day_time, "day" to PosDateTime.formatDayTime(since).substringBefore(' '), "time" to time)
    }
}
