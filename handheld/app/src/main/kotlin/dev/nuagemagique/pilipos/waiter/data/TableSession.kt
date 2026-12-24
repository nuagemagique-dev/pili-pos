package dev.nuagemagique.pilipos.waiter.data

import dev.nuagemagique.pilipos.waiter.core.DraftView
import dev.nuagemagique.pilipos.waiter.core.ErrorView
import dev.nuagemagique.pilipos.waiter.core.HandheldClientInterface
import dev.nuagemagique.pilipos.waiter.core.TableView
import dev.nuagemagique.pilipos.waiter.di.ApplicationScope
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import javax.inject.Inject
import javax.inject.Singleton

/** The open table, for the menu and the order. */
data class TableState(
    val number: Int = 0,
    val label: String = "",
    /** Null until it is read. */
    val view: TableView? = null,
    val error: ErrorView? = null,
    /** The draft line touched last: the strip of the menu shows it. */
    val touchedKey: String? = null,
    /** Grows with each change of a line, for its flash. */
    val touches: Int = 0,
) {
    val draft: DraftView? get() = view?.draft

    /** Articles of the draft. */
    val draftCount: Int get() = draft?.articles ?: 0
}

/** The number of articles of a draft. */
val DraftView.articles: Int get() = lines.sumOf { it.quantity }

/** The view with a newer [draft]: the estimate of the table moves by what the draft moved. */
internal fun TableView.withDraft(draft: DraftView): TableView =
    copy(draft = draft, tableEstimateCents = tableEstimateCents - this.draft.estimateCents + draft.estimateCents)

/** Reads the open table, again when the till says that something changed, and edits its draft. */
@Singleton
class TableSession
    @Inject
    constructor(
        private val store: AppStore,
        private val plan: PlanStore,
        @param:ApplicationScope private val scope: CoroutineScope,
    ) {
        private val state = MutableStateFlow(TableState())
        val table: StateFlow<TableState> = state.asStateFlow()

        /** Edits in the order of the taps. */
        private val edits = Mutex()
        private var changes = 0

        init {
            scope.launch { store.tablesTick.drop(1).collect { if (state.value.number != 0) reload() } }
        }

        /** Shows table [number]; the last known state stays when it is the same table. */
        fun open(number: Int) {
            if (state.value.number != number) state.value = TableState(number, plan.labelOf(number))
            scope.launch { reload() }
        }

        suspend fun reload() {
            val number = state.value.number
            val before = changes
            val answer = store.ask { it.table(number) }
            state.update { now ->
                when {
                    now.number != number -> now
                    answer is Answer.Failed -> now.copy(error = answer.error)
                    else -> {
                        val view = (answer as Answer.Ok).value
                        // A line added meanwhile is newer than the answer.
                        val draft = now.draft?.takeIf { changes != before } ?: view.draft
                        now.copy(label = view.card.label, view = view.withDraft(draft), error = null)
                    }
                }
            }
        }

        /** Changes the draft of the open table; the line it touched becomes the last one. */
        suspend fun edit(change: (HandheldClientInterface, Int) -> DraftView): Answer<DraftView> {
            val number = state.value.number
            return edits.withLock {
                changes++
                val answer = store.ask { change(it, number) }
                if (answer is Answer.Ok) show(number, answer.value)
                answer
            }
        }

        /** Removes every line of the draft. */
        suspend fun clear(): Answer<DraftView> =
            edit { client, number ->
                client.draftClear(number)
                client.draft(number)
            }

        private fun show(
            number: Int,
            draft: DraftView,
        ) {
            state.update { now ->
                val view = now.view
                if (now.number != number || view == null) return@update now
                val touched = touchedIn(now.draft, draft) ?: now.touchedKey?.takeIf { key -> draft.lines.any { it.key == key } }
                now.copy(view = view.withDraft(draft), touchedKey = touched ?: draft.lines.lastOrNull()?.key, touches = now.touches + 1)
            }
            plan.draftChanged(number, draft.articles)
        }
    }

/** The key of the line of [after] that is new or changed. */
private fun touchedIn(
    before: DraftView?,
    after: DraftView,
): String? =
    after.lines
        .lastOrNull { line ->
            val old = before?.lines?.firstOrNull { it.key == line.key }
            old == null || old.quantity != line.quantity || old.note != line.note
        }?.key
