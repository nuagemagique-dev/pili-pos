package dev.nuagemagique.pilipos.waiter.feature.login

import dev.nuagemagique.pilipos.waiter.FakeClient
import dev.nuagemagique.pilipos.waiter.Rig
import dev.nuagemagique.pilipos.waiter.Samples
import dev.nuagemagique.pilipos.waiter.core.HandheldClientInterface
import dev.nuagemagique.pilipos.waiter.core.HandheldException
import dev.nuagemagique.pilipos.waiter.core.UserView
import dev.nuagemagique.pilipos.waiter.ui.components.NumPadKey
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Test

private const val SECONDS = 1_000L

/** The countdown of a locked PIN belongs to one person. */
@OptIn(ExperimentalCoroutinesApi::class)
class LoginViewModelTest {
    private val fake = FakeClient()

    /** Every PIN is wrong once too often: locked for [locked] seconds. */
    private var locked = 30
    private val client =
        object : HandheldClientInterface by fake {
            override suspend fun login(
                staffId: String,
                pin: String,
            ): UserView = throw HandheldException.Server(Samples.error("pin_locked", "seconds" to locked.toString()))
        }
    private val rig = Rig(client = fake, opened = client)
    private lateinit var model: LoginViewModel
    private val pin get() = model.login.value.pin

    @Before
    fun main() {
        Dispatchers.setMain(rig.dispatcher)
        rig.begin()
        model = LoginViewModel(rig.store)
        rig.settle()
    }

    @After
    fun reset() = Dispatchers.resetMain()

    private fun lock(person: Int) {
        model.choose(Samples.staff()[person])
        repeat(4) { model.key(NumPadKey.Digit('1')) }
        rig.settle()
    }

    @Test
    fun `the pad opens again when the time is over`() {
        lock(0)
        assertEquals(30, pin!!.lockedFor)
        rig.after(10 * SECONDS)
        assertEquals(20, pin!!.lockedFor)
        rig.after(20 * SECONDS)
        assertEquals(0, pin!!.lockedFor)
        assertNull(pin!!.error)
    }

    @Test
    fun `another person is not locked by the countdown of the first`() {
        lock(0)
        model.back()
        model.choose(Samples.staff()[1])
        rig.after(5 * SECONDS)
        assertEquals(0, pin!!.lockedFor)
        assertNull(pin!!.error)
    }

    @Test
    fun `a second countdown runs alone, second by second`() {
        lock(0)
        rig.after(5 * SECONDS)
        model.back()
        locked = 60
        lock(1)
        assertEquals(60, pin!!.lockedFor)
        repeat(20) { second ->
            rig.after(SECONDS)
            assertEquals(59 - second, pin!!.lockedFor)
        }
    }
}
