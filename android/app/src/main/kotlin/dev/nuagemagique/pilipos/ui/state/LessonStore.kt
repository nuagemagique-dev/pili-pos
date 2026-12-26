package dev.nuagemagique.pilipos.ui.state

import dev.nuagemagique.pilipos.di.ApplicationScope
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import javax.inject.Inject
import javax.inject.Singleton

/**
 * The lesson "Premier service" as far as it went. Its exercises are the [ServiceAct]s, in their order; one done before
 * its turn counts too.
 */
data class Lesson(
    val done: Set<ServiceAct> = emptySet(),
    val skipped: Set<ServiceAct> = emptySet(),
    /** "Quitter" was tapped before the last exercise. */
    val quit: Boolean = false,
) {
    /** The exercise asked now, null once the lesson is over. */
    val current: ServiceAct?
        get() = if (quit) null else ServiceAct.entries.firstOrNull { it !in done && it !in skipped }
}

/**
 * The guided lesson of a new member of staff, in training mode only. It fakes nothing: an exercise is ticked when
 * [OrderStore.acts] tells that the till really did it. The lesson lives in memory, survives a lock or another login,
 * and goes away with the training mode.
 */
@Singleton
class LessonStore
    @Inject
    constructor(
        private val settings: PosSettingsStore,
        order: OrderStore,
        @ApplicationScope scope: CoroutineScope,
    ) {
        private val mutableLesson = MutableStateFlow<Lesson?>(null)

        /** The lesson in progress, or null. */
        val lesson: StateFlow<Lesson?> = mutableLesson.asStateFlow()

        init {
            // Undispatched: subscribed when the constructor returns (the acts have no replay).
            scope.launch(start = CoroutineStart.UNDISPATCHED) {
                order.acts.collect { act -> mutableLesson.update { it?.after(act) } }
            }
            scope.launch(start = CoroutineStart.UNDISPATCHED) {
                settings.trainingMode.collect { training -> if (!training) close() }
            }
        }

        /** Starts from the first exercise; does nothing outside the training mode. */
        fun start() {
            if (settings.trainingMode.value) mutableLesson.value = Lesson()
        }

        /** "Passer": the next exercise, this one left undone. */
        fun skip() =
            mutableLesson.update { lesson ->
                lesson?.current?.let { lesson.copy(skipped = lesson.skipped + it) } ?: lesson
            }

        /** "Quitter": straight to the end, which offers to switch the training mode off. */
        fun quit() = mutableLesson.update { it?.copy(quit = true) }

        /** The lesson goes away, the till stays in training mode. */
        fun close() {
            mutableLesson.value = null
        }

        /** Switches the training mode off, the lesson with it. The refusal of the engine is thrown. */
        suspend fun leaveTraining() {
            settings.setTrainingMode(false)
            close()
        }

        private fun Lesson.after(act: ServiceAct): Lesson = if (current == null) this else copy(done = done + act)
    }
