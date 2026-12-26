package dev.nuagemagique.pilipos.ui.scaffold

import androidx.compose.foundation.layout.Column
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import com.github.takahirom.roborazzi.captureRoboImage
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import dev.nuagemagique.pilipos.ui.components.TrainingBanner
import dev.nuagemagique.pilipos.ui.state.Lesson
import dev.nuagemagique.pilipos.ui.state.ServiceAct
import dev.nuagemagique.pilipos.ui.text.ProvideUiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h200dp-mdpi")
class LessonBannerTest {
    @get:Rule
    val compose = createComposeRule()

    private val catalog = I18nTestSupport.catalog()
    private val taps = mutableListOf<String>()

    private fun show(
        lesson: Lesson,
        isManager: Boolean = true,
    ) {
        val actions = LessonActions({ taps += "skip" }, { taps += "quit" }, { taps += "leave" }, { taps += "stay" })
        compose.setContent {
            PiliTheme(training = true) {
                ProvideUiText(AppLanguage.FR, catalog) {
                    Column {
                        TrainingBanner()
                        LessonBanner(lesson, isManager, actions)
                    }
                }
            }
        }
        compose.waitForIdle()
    }

    private fun text(
        id: Int,
        vars: Map<String, Any> = emptyMap(),
    ) = catalog.text(id, AppLanguage.FR, vars)

    @Test
    fun theCurrentExerciseIsToldAndCanBePassedOrQuit() {
        show(Lesson(done = setOf(ServiceAct.TABLE_SENT, ServiceAct.NOTE_WRITTEN)))

        compose.onNodeWithTag("lesson_title").assertTextEquals(text(R.string.ui_lesson_correction_title))
        compose.onNodeWithTag("lesson_hint").assertTextEquals(text(R.string.ui_lesson_correction_hint))
        compose.onNodeWithTag("lesson_leave_training").assertDoesNotExist()
        compose.onNodeWithTag("lesson_skip").performClick()
        compose.onNodeWithTag("lesson_quit").performClick()

        assertEquals(listOf("skip", "quit"), taps)
        compose.onRoot().captureRoboImage("src/test/screenshots/components/lesson_step.png")
    }

    /** Once everything is in the kitchen the cart shows "Autre", not "PAYER": the hint names both, as written there. */
    @Test
    fun theSeparatePaymentNamesTheButtonsOfTheCart() {
        for (language in AppLanguage.entries) {
            val hint = catalog.text(R.string.ui_lesson_split_hint, language)
            for (button in listOf("other", "pay")) {
                val label = catalog.text(button, language)
                assertTrue("$language: $label", QUOTES.any { (open, close) -> "$open$label$close" in hint })
            }
        }

        show(Lesson(done = ServiceAct.entries.toSet() - ServiceAct.PAID_SEPARATELY))

        compose.onNodeWithTag("lesson_hint").assertTextEquals(text(R.string.ui_lesson_split_hint))
        compose.onRoot().captureRoboImage("src/test/screenshots/components/lesson_split.png")
    }

    @Test
    fun theEndOffersAManagerToLeaveTraining() {
        show(Lesson(done = ServiceAct.entries.toSet()))

        compose.onNodeWithTag("lesson_title").assertTextEquals(text(R.string.ui_lesson_over, mapOf("done" to 5)))
        compose.onNodeWithTag("lesson_hint").assertTextEquals(text(R.string.ui_lesson_over_manager))
        compose.onNodeWithTag("lesson_skip").assertDoesNotExist()
        compose.onNodeWithTag("lesson_leave_training").performClick()
        compose.onNodeWithTag("lesson_stay").performClick()

        assertEquals(listOf("leave", "stay"), taps)
        compose.onRoot().captureRoboImage("src/test/screenshots/components/lesson_end.png")
    }

    @Test
    fun someoneElseIsToldToAskAManager() {
        show(Lesson(quit = true), isManager = false)

        compose.onNodeWithTag("lesson_hint").assertTextEquals(text(R.string.ui_lesson_over_staff))
        compose.onNodeWithTag("lesson_leave_training").assertDoesNotExist()
        compose.onNodeWithTag("lesson_stay").assertIsDisplayed()
    }

    private companion object {
        val QUOTES = listOf("\u00AB\u00A0" to "\u00A0\u00BB", "\u00AB " to " \u00BB", "\u201C" to "\u201D")
    }
}
