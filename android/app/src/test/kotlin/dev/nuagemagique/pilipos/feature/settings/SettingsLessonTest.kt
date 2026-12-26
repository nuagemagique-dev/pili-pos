package dev.nuagemagique.pilipos.feature.settings

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.ui.state.ServiceAct
import io.mockk.coEvery
import io.mockk.coVerify
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** "Premier service" of the settings: it goes through the training switch and its rules, never around them. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class SettingsLessonTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val context: Context = ApplicationProvider.getApplicationContext()

    private class Rig(
        val env: SettingsEnv,
        val model: SettingsViewModel,
    ) {
        val lesson get() = env.entry.lesson().lesson.value
        val state get() = model.state.value
    }

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private suspend fun TestScope.start(): Rig {
        val f = settingsFixture(tmp.root)
        coEvery { f.engine.setTrainingMode(any(), any()) } answers { firstArg() }
        val env = settingsEnv(f, context)
        openEngine(env)
        with(env) { loginAs(admin) }
        val model = SettingsViewModel(env.entry)
        runCurrent()
        return Rig(env, model)
    }

    /** "Commencer", then the confirm button of the training question. */
    private fun TestScope.askLesson(r: Rig) {
        r.model.startLesson()
        runCurrent()
        assertTrue(r.state.trainingArmed)
        coVerify(exactly = 0) { r.env.f.engine.setTrainingMode(any(), any()) }
        r.model.toggleTraining()
        runCurrent()
    }

    @Test
    fun theLessonStartsOnceTheManagersPinTurnedTrainingOn() =
        runTest {
            val r = start()

            askLesson(r)
            assertTrue(r.state.trainingPin)
            assertNull(r.lesson)
            r.model.enableTraining("1234")
            r.model.closeTrainingPin()
            runCurrent()

            coVerify(exactly = 1) { r.env.f.engine.setTrainingMode(true, "1234") }
            assertEquals(ServiceAct.TABLE_SENT, r.lesson?.current)
        }

    @Test
    fun aCancelledQuestionOrPinForgetsTheLesson() =
        runTest {
            val r = start()
            r.model.startLesson()
            r.model.cancelTraining()
            askLesson(r)
            r.model.closeTrainingPin()

            // The switch used later for itself starts no lesson.
            r.model.toggleTraining()
            r.model.toggleTraining()
            r.model.enableTraining("1234")
            runCurrent()

            assertTrue(r.state.training)
            assertNull(r.lesson)
        }

    @Test
    fun inTrainingModeTheLessonStartsAtOnce() =
        runTest {
            val r = start()
            r.model.enableTraining("1234")
            runCurrent()

            r.model.startLesson()

            assertFalse(r.state.trainingArmed)
            assertEquals(ServiceAct.TABLE_SENT, r.lesson?.current)
        }
}
