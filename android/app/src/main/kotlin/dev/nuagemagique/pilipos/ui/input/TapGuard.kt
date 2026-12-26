package dev.nuagemagique.pilipos.ui.input

/** After a tap, how long the next one is taken for its double, in milliseconds: a deliberate one comes later. */
internal const val DOUBLE_TAP_MS = 700L

/**
 * Tells a deliberate tap from the second half of a double tap. A tap that moves the screen puts another button under
 * the finger, so the screen [hold]s its buttons for a moment and asks [open] before it acts. [uptime] is a clock in
 * milliseconds that never jumps. Main thread only.
 */
internal class TapGuard(
    private val uptime: () -> Long,
) {
    private var heldUntil = Long.MIN_VALUE

    /** Ignores the taps of the next [millis] milliseconds; a longer hold already running stays. */
    fun hold(millis: Long = DOUBLE_TAP_MS) {
        heldUntil = maxOf(heldUntil, uptime() + millis)
    }

    /** True when a tap made now is a deliberate one. */
    fun open(): Boolean = uptime() >= heldUntil
}
