package dev.nuagemagique.pilipos.waiter.robo

import android.app.Activity
import android.content.Intent
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTouchInput
import com.github.takahirom.roborazzi.captureRoboImage
import dagger.hilt.android.testing.HiltAndroidRule
import dagger.hilt.android.testing.HiltAndroidTest
import dagger.hilt.android.testing.HiltTestApplication
import dev.nuagemagique.pilipos.waiter.MainActivity
import dev.nuagemagique.pilipos.waiter.Samples
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowSystemClock
import java.time.Duration

/** One table from the login to its ticket, in the real app over a fake core; the pictures follow the mock-ups. */
@HiltAndroidTest
@RunWith(RobolectricTestRunner::class)
@Config(application = HiltTestApplication::class, qualifiers = "fr-w360dp-h760dp-xhdpi")
class ServiceFlowTest {
    @get:Rule(order = 0)
    val fakes = FakesRule()

    @get:Rule(order = 1)
    val hilt = HiltAndroidRule(this)

    @get:Rule(order = 2)
    val rule = createAndroidComposeRule<MainActivity>()

    private val client get() = Fakes.client

    private fun shoot(name: String) {
        rule.waitForIdle()
        rule.onRoot().captureRoboImage("src/test/screenshots/flow/$name.png")
    }

    /** A tap a second after the last one: the buttons ignore touches just after a change of screen. */
    private fun tap(tag: String) {
        rule.waitForIdle()
        ShadowSystemClock.advanceBy(Duration.ofSeconds(1))
        rule.onNodeWithTag(tag).performClick()
        rule.waitForIdle()
    }

    private fun asked() = shadowOf(rule.activity).nextStartedActivityForResult

    private fun login() {
        tap("staff_1")
        "123".forEach { tap("numpad_key_$it") }
        shoot("1-login")
        tap("numpad_key_4")
    }

    @Test
    fun `a table is ordered, sent, paid and printed`() {
        login()
        shoot("2-tables")
        tap("table_12")
        tap("add")
        tap("product_6")
        tap("product_6")
        shoot("3-menu")
        tap("review")
        tap("add")
        rule.onNodeWithTag("categories").performScrollToNode(hasTestTag("category_8"))
        tap("category_8")
        tap("product_403")
        tap("review")
        shoot("4-order")
        tap("send")
        assertEquals(listOf("send"), client.calls)
        rule.onNodeWithTag("plan").assertIsDisplayed()
        tap("table_12")
        shoot("5-order-pay")
        tap("pay")
        shoot("6-payment")
        // Three quick taps: one launch.
        ShadowSystemClock.advanceBy(Duration.ofSeconds(1))
        rule.onNodeWithTag("charge").performTouchInput { repeat(3) { click() } }
        rule.waitForIdle()
        shoot("7-in-payment-app")
        val payment = asked()
        assertNull(asked())
        assertEquals(1, client.launches)
        rule.runOnUiThread {
            rule.activity.activityResultRegistry.dispatchResult(
                payment.requestCode,
                Activity.RESULT_OK,
                Intent().putExtra("SIM_RESULT", "approved"),
            )
        }
        shoot("8-ticket")
        assertEquals(1, Fakes.printer.papers.size)
        tap("finish")
        rule.onNodeWithTag("plan").assertIsDisplayed()
    }

    @Test
    fun `the second tap of a double tap does not reach the next screen`() {
        login()
        client.order = Samples.fullOrder()
        tap("table_12")
        ShadowSystemClock.advanceBy(Duration.ofSeconds(1))
        rule.onNodeWithTag("pay").performClick()
        rule.waitForIdle()
        rule.onNodeWithTag("charge").performClick()
        rule.waitForIdle()
        assertEquals(emptyList<String>(), client.calls)
        rule.onNodeWithTag("charge").assertIsDisplayed()
    }

    @Test
    fun `a wrong pin says so`() {
        client.pin = "9999"
        tap("staff_1")
        "1234".forEach { tap("numpad_key_$it") }
        shoot("pin-wrong")
        client.pin = "1234"
        "1234".forEach { tap("numpad_key_$it") }
        rule.onNodeWithTag("plan").assertIsDisplayed()
        rule.onNodeWithText("Tables").assertIsDisplayed()
    }
}
