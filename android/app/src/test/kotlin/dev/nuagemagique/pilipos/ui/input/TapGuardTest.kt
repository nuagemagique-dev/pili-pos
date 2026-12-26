package dev.nuagemagique.pilipos.ui.input

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** An uptime where every tap comes a second after the one before: the deliberate taps of most tests. */
internal fun unhurried(): () -> Long {
    var now = 0L
    return {
        now += 1_000L
        now
    }
}

class TapGuardTest {
    private var now = 10_000L
    private val guard = TapGuard { now }

    @Test
    fun aGuardIsOpenUntilItIsHeld() {
        assertTrue(guard.open())

        guard.hold()
        assertFalse(guard.open())
        now += DOUBLE_TAP_MS - 1
        assertFalse(guard.open())
        now += 1
        assertTrue(guard.open())
    }

    @Test
    fun aShorterHoldNeverEndsALongerOne() {
        guard.hold(700)
        now += 100
        guard.hold(400)
        now += 500

        assertFalse(guard.open())
        now += 100
        assertTrue(guard.open())
    }
}
