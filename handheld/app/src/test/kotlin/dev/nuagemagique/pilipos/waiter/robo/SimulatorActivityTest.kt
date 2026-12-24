package dev.nuagemagique.pilipos.waiter.robo

import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Looper
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.junit4.v2.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performSemanticsAction
import androidx.test.core.app.ActivityScenario
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.waiter.payment.SimulatedEnd
import dev.nuagemagique.pilipos.waiter.payment.SimulatorAction
import dev.nuagemagique.pilipos.waiter.payment.SimulatorActivity
import dev.nuagemagique.pilipos.waiter.payment.SimulatorMemory
import dev.nuagemagique.pilipos.waiter.payment.WORLDLINE_ACTION
import dev.nuagemagique.pilipos.waiter.payment.WORLDLINE_PACKAGE
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import java.io.File

/** The payment app of a debug build answers like `crates/pos-softpos/src/simulator.rs` reads. */
@RunWith(RobolectricTestRunner::class)
@Config(application = android.app.Application::class, qualifiers = "fr-w360dp-h760dp-xhdpi")
class SimulatorActivityTest {
    @get:Rule
    val rule = createEmptyComposeRule()

    private val app get() = ApplicationProvider.getApplicationContext<android.app.Application>()

    private fun intent(kind: String) =
        Intent(app, SimulatorActivity::class.java)
            .putExtra("SIM_SESSION", "S1")
            .putExtra("SIM_KIND", kind)
            .putExtra("SIM_REFERENCE", "R1")
            .apply { if (kind == "charge") putExtra("SIM_AMOUNT", "4130") }

    private fun answerTo(
        kind: String,
        end: SimulatedEnd? = null,
    ): Pair<Int, Map<String, String?>> =
        ActivityScenario.launchActivityForResult<SimulatorActivity>(intent(kind)).use { scenario ->
            if (end != null) {
                rule.onNodeWithTag("sim_${end.name}").performSemanticsAction(SemanticsActions.OnClick)
                shadowOf(Looper.getMainLooper()).idle()
                assertTrue("the choice did not arrive", SimulatorMemory(app).recall("S1").isNotEmpty())
            }
            val result = scenario.result
            val extras = result.resultData?.extras
            result.resultCode to extras?.keySet().orEmpty().associateWith { extras?.getString(it) }
        }

    private val approved = mapOf("SIM_RESULT" to "approved", "SIM_REFERENCE" to "R1", "SIM_AMOUNT" to "4130", "SIM_BRAND" to "VISA")

    @Test
    fun `an approval is told, and told again`() {
        assertEquals(Activity.RESULT_OK to approved, answerTo("charge", SimulatedEnd.APPROVE))
        assertEquals(approved, answerTo("recover").second)
    }

    @Test
    fun `a lost answer is found by a recovery`() {
        assertEquals(emptyMap<String, String?>(), answerTo("charge", SimulatedEnd.LOSE_APPROVED).second)
        assertEquals(approved, answerTo("recover").second)
    }

    @Test
    fun `a session nobody knows is unknown`() {
        assertEquals("unknown", answerTo("recover").second["SIM_RESULT"])
    }

    @Test
    fun `the simulator is for this app only`() {
        val info = app.packageManager.getActivityInfo(Intent(app, SimulatorActivity::class.java).component!!, PackageManager.GET_META_DATA)
        assertFalse(info.exported)
    }

    @Test
    fun `the words of the intents are those of the core`() {
        val sources = File(System.getProperty("piliRepoRoot")!!, "crates/pos-softpos/src")
        val text = sources.walk().filter { it.extension == "rs" }.joinToString("\n") { it.readText() }
        listOf(checkNotNull(SimulatorAction), WORLDLINE_ACTION, WORLDLINE_PACKAGE, "SIM_SESSION", "SIM_KIND", "SIM_BRAND").forEach {
            assertTrue(it, "\"$it\"" in text)
        }
    }
}
