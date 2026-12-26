package dev.nuagemagique.pilipos.ui.scaffold

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.ui.components.PiliButton
import dev.nuagemagique.pilipos.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.ui.state.Lesson
import dev.nuagemagique.pilipos.ui.state.ServiceAct
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** Diameter of an exercise's mark. */
private val MarkSize = 32.dp

/** What the buttons of the lesson banner do. */
internal data class LessonActions(
    val onSkip: () -> Unit = {},
    val onQuit: () -> Unit = {},
    val onLeaveTraining: () -> Unit = {},
    val onStay: () -> Unit = {},
)

/** The banner of the lesson in progress of [entry], nothing without one. */
@Composable
internal fun LessonBannerHost(
    entry: ScaffoldEntryPoint,
    isManager: Boolean,
) {
    val store = entry.lesson()
    val lesson by store.lesson.collectAsState()
    val scope = rememberCoroutineScope()
    lesson?.let {
        LessonBanner(
            it,
            isManager,
            LessonActions(
                onSkip = store::skip,
                onQuit = store::quit,
                onLeaveTraining = { scope.launch { leaveTraining(entry) } },
                onStay = store::close,
            ),
        )
    }
}

/** The engine refuses while an order is open: its reason is shown and the lesson stays at its end. */
@Suppress("TooGenericExceptionCaught")
private suspend fun leaveTraining(entry: ScaffoldEntryPoint) {
    try {
        entry.lesson().leaveTraining()
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        entry.errors().show(e, entry.settings().language.value)
    }
}

/**
 * The lesson "Premier service" under the training banner: what to do next, with a mark per exercise, "Passer" and
 * "Quitter"; at its end, the offer to leave the training mode (managers only, as in Config). It takes its own row, so
 * it hides nothing of the screen it talks about.
 * Test tags: `lesson_banner`, `lesson_skip`, `lesson_quit`, `lesson_leave_training`, `lesson_stay`.
 */
@Composable
internal fun LessonBanner(
    lesson: Lesson,
    isManager: Boolean,
    actions: LessonActions,
    modifier: Modifier = Modifier,
) {
    val dimens = PiliTheme.dimens
    val current = lesson.current
    Row(
        modifier
            .fillMaxWidth()
            .background(PiliTheme.colors.bgSecondary)
            .padding(horizontal = dimens.spaceLg, vertical = dimens.spaceSm)
            .testTag("lesson_banner"),
        horizontalArrangement = Arrangement.spacedBy(dimens.spaceMd),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(dimens.spaceXs)) {
            ServiceAct.entries.forEachIndexed { index, act -> Mark(index + 1, done = act in lesson.done, current = act == current) }
        }
        LessonText(lesson, isManager, Modifier.weight(1f))
        if (current != null) {
            LessonButton(uiText(R.string.ui_lesson_skip), "lesson_skip", PiliButtonVariant.Outline, actions.onSkip)
            LessonButton(uiText(R.string.ui_lesson_quit), "lesson_quit", PiliButtonVariant.Outline, actions.onQuit)
        } else {
            if (isManager) {
                LessonButton(
                    uiText(R.string.ui_lesson_leave_training),
                    "lesson_leave_training",
                    PiliButtonVariant.Training,
                    actions.onLeaveTraining,
                )
            }
            LessonButton(uiText(R.string.ui_lesson_stay), "lesson_stay", PiliButtonVariant.Outline, actions.onStay)
        }
    }
}

@Composable
private fun LessonButton(
    text: String,
    tag: String,
    variant: PiliButtonVariant,
    onClick: () -> Unit,
) = PiliButton(text = text, onClick = onClick, variant = variant, modifier = Modifier.testTag(tag))

/** The title and the instruction of the current exercise, or the end of the lesson. */
@Composable
private fun LessonText(
    lesson: Lesson,
    isManager: Boolean,
    modifier: Modifier = Modifier,
) {
    val t = PiliTheme.typography
    val current = lesson.current
    val title = current?.let { uiText(titleOf(it)) } ?: uiText(R.string.ui_lesson_over, "done" to lesson.done.size)
    val hint =
        when {
            current != null -> uiText(hintOf(current))
            isManager -> uiText(R.string.ui_lesson_over_manager)
            else -> uiText(R.string.ui_lesson_over_staff)
        }
    Column(modifier.semantics { liveRegion = LiveRegionMode.Polite }) {
        Text(
            title,
            style = t.body.copy(fontSize = t.sizePrice, fontWeight = t.weightBold),
            color = PiliTheme.colors.textPrimary,
            modifier = Modifier.testTag("lesson_title"),
        )
        Text(
            hint,
            style = t.body,
            color = PiliTheme.colors.textSecondary,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.testTag("lesson_hint"),
        )
    }
}

/** The number of an exercise, or its tick once done; the current one is filled. */
@Composable
private fun Mark(
    number: Int,
    done: Boolean,
    current: Boolean,
) {
    val c = PiliTheme.colors
    val t = PiliTheme.typography
    Box(
        Modifier
            .size(MarkSize)
            .then(if (current) Modifier.background(c.accentTraining, CircleShape) else Modifier.border(2.dp, c.border, CircleShape)),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            if (done) "\u2713" else number.toString(),
            style = t.body.copy(fontWeight = t.weightBold),
            color = if (current || done) c.textPrimary else c.textSecondary,
        )
    }
}

private fun titleOf(act: ServiceAct): Int =
    when (act) {
        ServiceAct.TABLE_SENT -> R.string.ui_lesson_table_title
        ServiceAct.NOTE_WRITTEN -> R.string.ui_lesson_note_title
        ServiceAct.SENT_DISH_REMOVED -> R.string.ui_lesson_correction_title
        ServiceAct.TAKEAWAY_SOLD -> R.string.ui_lesson_takeaway_title
        ServiceAct.PAID_SEPARATELY -> R.string.ui_lesson_split_title
    }

private fun hintOf(act: ServiceAct): Int =
    when (act) {
        ServiceAct.TABLE_SENT -> R.string.ui_lesson_table_hint
        ServiceAct.NOTE_WRITTEN -> R.string.ui_lesson_note_hint
        ServiceAct.SENT_DISH_REMOVED -> R.string.ui_lesson_correction_hint
        ServiceAct.TAKEAWAY_SOLD -> R.string.ui_lesson_takeaway_hint
        ServiceAct.PAID_SEPARATELY -> R.string.ui_lesson_split_hint
    }
