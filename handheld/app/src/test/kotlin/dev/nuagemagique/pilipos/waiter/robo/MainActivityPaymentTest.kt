package dev.nuagemagique.pilipos.waiter.robo

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.os.Looper
import dagger.hilt.android.testing.HiltAndroidRule
import dagger.hilt.android.testing.HiltAndroidTest
import dagger.hilt.android.testing.HiltTestApplication
import dev.nuagemagique.pilipos.waiter.MainActivity
import dev.nuagemagique.pilipos.waiter.Samples
import dev.nuagemagique.pilipos.waiter.core.PaymentStep
import dev.nuagemagique.pilipos.waiter.payment.ChargeRequest
import dev.nuagemagique.pilipos.waiter.payment.PaymentController
import dev.nuagemagique.pilipos.waiter.payment.PaymentFrame
import dev.nuagemagique.pilipos.waiter.payment.PaymentLauncher
import dev.nuagemagique.pilipos.waiter.payment.SimulatorAction
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.android.controller.ActivityController
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowChoreographer
import java.time.Duration
import javax.inject.Inject

/** The payment through the real activity: its result contract, a rotation, and an activity that Android rebuilt. */
@HiltAndroidTest
@RunWith(RobolectricTestRunner::class)
@Config(application = HiltTestApplication::class, qualifiers = "fr-w360dp-h760dp-xhdpi")
class MainActivityPaymentTest {
    @get:Rule(order = 0)
    val fakes = FakesRule()

    @get:Rule(order = 1)
    val hilt = HiltAndroidRule(this)

    @Inject lateinit var payments: PaymentController

    @Inject lateinit var launcher: PaymentLauncher

    private val client get() = Fakes.client
    private val approved = Intent().putExtra("SIM_RESULT", "approved").putExtra("SIM_AMOUNT", Samples.TOTAL)

    private fun open(saved: Bundle? = null): ActivityController<MainActivity> =
        Robolectric.buildActivity(MainActivity::class.java).create(saved).start().also {
            if (saved != null) it.restoreInstanceState(saved)
            it.resume().visible()
            settle()
        }

    /** Frames come with the time: else the spinner of a running payment would never let the looper rest. */
    @Before
    fun framesByTheClock() {
        hilt.inject()
        ShadowChoreographer.setPaused(true)
        ShadowChoreographer.setFrameDelay(Duration.ofMillis(16))
    }

    private fun settle() = shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(200))

    private fun charge() {
        payments.confirm(ChargeRequest(Samples.TABLE, Samples.LABEL, Samples.ORDER, Samples.TOTAL, articles = 7))
        repeat(5) { payments.charge() }
        settle()
    }

    /** What this activity opened for a result: the request code and the intent. */
    private fun MainActivity.asked() = shadowOf(this).nextStartedActivityForResult

    private fun MainActivity.gets(
        code: Int,
        data: Intent?,
    ) {
        activityResultRegistry.dispatchResult(code, Activity.RESULT_OK, data)
        settle()
    }

    @Test
    fun `the payment app gets the extras of the core and its answer comes back as text`() {
        val controller = open()
        charge()
        val asked = controller.get().asked()
        assertEquals(SimulatorAction, asked.intent.action)
        assertEquals(controller.get().packageName, asked.intent.`package`)
        assertEquals(setOf("SIM_SESSION", "SIM_KIND", "SIM_REFERENCE", "SIM_AMOUNT"), asked.intent.extras!!.keySet())
        assertNull("opened once", controller.get().asked())
        controller.pause()
        controller.get().gets(asked.requestCode, approved)
        assertEquals(listOf<Map<String, String>?>(mapOf("SIM_RESULT" to "approved", "SIM_AMOUNT" to "4130")), client.answers)
        assertEquals(1, Fakes.printer.papers.size)
    }

    @Test
    fun `a rotation during the payment opens nothing and keeps the answer`() {
        val first = open()
        charge()
        val code = first.get().asked().requestCode
        val saved = Bundle()
        first
            .pause()
            .stop()
            .saveInstanceState(saved)
            .destroy()
        val second = open(saved)
        assertNull(second.get().asked())
        assertEquals(PaymentFrame.IN_APP, payments.payment.value!!.frame)
        second.get().gets(code, approved)
        assertEquals(1, client.answers.size)
        assertEquals(1, client.launches)
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofSeconds(5))
        assertEquals("no second answer", 1, client.answers.size)
    }

    @Test
    fun `an answer finds its payment in a new process`() {
        client.keep(Samples.payment(PaymentStep.InPaymentApp, "PAY-1"))
        val first = open()
        // What the first process left: the payment app is open for PAY-1. Its launcher then forgets, as a new one would.
        launcher.answer(null)
        val before = client.answers.size
        val saved = Bundle()
        launcher.restore(Bundle().apply { putString("waiter.awaited_payment", "PAY-1") })
        first.get().open(Samples.launch("charge", "PAY-1"))
        val code = first.get().asked().requestCode
        first
            .pause()
            .stop()
            .saveInstanceState(saved)
            .destroy()
        assertNotNull(saved.getString("waiter.awaited_payment"))
        client.restart()
        val second = open(saved)
        second.get().gets(code, approved)
        assertEquals(before + 1, client.answers.size)
        assertEquals("approved", client.answers.last()!!["SIM_RESULT"])
        assertEquals(0, client.launches)
    }

    @Test
    fun `nothing comes back when the payment app was closed without an answer`() {
        val controller = open()
        charge()
        val code = controller.get().asked().requestCode
        client.result = { PaymentStep.Unknown }
        controller.pause()
        controller.get().gets(code, null)
        assertEquals(listOf<Map<String, String>?>(null), client.answers)
        assertEquals(PaymentFrame.UNKNOWN, payments.payment.value!!.frame)
    }

    /** Not only a missing app: any refusal of the launch (here IllegalStateException, like SecurityException) is caught. */
    @Test
    fun `a launch that Android refuses is an app that did not open`() {
        val controller = open()
        controller
            .pause()
            .stop()
            .destroy()
        assertFalse(controller.get().open(Samples.launch("charge", "PAY-1")))
    }

    @Test
    fun `back does not leave a running payment`() {
        val controller = open()
        charge()
        controller.get().onBackPressedDispatcher.onBackPressed()
        settle()
        assertEquals(false, controller.get().isFinishing)
        assertEquals(PaymentFrame.IN_APP, payments.payment.value!!.frame)
    }
}
