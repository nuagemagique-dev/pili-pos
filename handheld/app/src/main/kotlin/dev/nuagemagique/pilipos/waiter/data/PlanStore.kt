package dev.nuagemagique.pilipos.waiter.data

import dev.nuagemagique.pilipos.waiter.core.ErrorView
import dev.nuagemagique.pilipos.waiter.core.TablesView
import dev.nuagemagique.pilipos.waiter.di.ApplicationScope
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import javax.inject.Inject
import javax.inject.Singleton

/** The plan of the tables as last read. */
data class PlanState(
    val view: TablesView? = null,
    val error: ErrorView? = null,
)

/** Reads the plan after a login and each time the till says it changed. */
@Singleton
class PlanStore
    @Inject
    constructor(
        private val store: AppStore,
        @param:ApplicationScope private val scope: CoroutineScope,
    ) {
        private val state = MutableStateFlow(PlanState())
        val plan: StateFlow<PlanState> = state.asStateFlow()

        init {
            scope.launch {
                combine(store.app, store.tablesTick) { app, tick -> (app.user != null) to tick }
                    .distinctUntilChanged()
                    .collect { (loggedIn, _) -> if (loggedIn) reload() }
            }
        }

        fun retry() {
            scope.launch { reload() }
        }

        suspend fun reload() {
            when (val answer = store.ask { it.tables() }) {
                is Answer.Ok -> state.value = PlanState(answer.value)
                // An old plan is better than none: the banner tells the link is down.
                is Answer.Failed -> state.update { it.copy(error = answer.error) }
            }
        }

        /** The label of table [number]; its number when the plan is not known. */
        fun labelOf(number: Int): String =
            state.value.view
                ?.tables
                ?.firstOrNull { it.number == number }
                ?.label ?: number.toString()

        /** The labels of the tables with a draft on this device. */
        fun tablesWithDraft(): List<String> =
            state.value.view
                ?.tables
                ?.filter { it.draftCount > 0u }
                ?.map { it.label }
                .orEmpty()

        /** The draft of table [number] has [count] articles now: no need to ask the till. */
        fun draftChanged(
            number: Int,
            count: Int,
        ) = state.update { now ->
            val view = now.view ?: return@update now
            val cards = view.tables.map { if (it.number == number) it.copy(draftCount = count.toUInt()) else it }
            now.copy(view = view.copy(tables = cards))
        }
    }
