package dev.nuagemagique.pilipos.waiter.feature.menu

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dagger.hilt.android.lifecycle.HiltViewModel
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.core.DraftView
import dev.nuagemagique.pilipos.waiter.core.HandheldClientInterface
import dev.nuagemagique.pilipos.waiter.core.NewLine
import dev.nuagemagique.pilipos.waiter.data.Answer
import dev.nuagemagique.pilipos.waiter.data.DevicePreferences
import dev.nuagemagique.pilipos.waiter.data.MenuEntry
import dev.nuagemagique.pilipos.waiter.data.MenuState
import dev.nuagemagique.pilipos.waiter.data.MenuStore
import dev.nuagemagique.pilipos.waiter.data.TableSession
import dev.nuagemagique.pilipos.waiter.data.TableState
import dev.nuagemagique.pilipos.waiter.i18n.UiText
import dev.nuagemagique.pilipos.waiter.i18n.errorText
import dev.nuagemagique.pilipos.waiter.i18n.shown
import dev.nuagemagique.pilipos.waiter.ui.feedback.Feedback
import dev.nuagemagique.pilipos.waiter.ui.feedback.ToastStore
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import javax.inject.Inject

/** What is open on the menu screen. */
data class MenuUi(
    /** Null shows the first category. */
    val category: Long? = null,
    /** Null when the search is closed. */
    val query: String? = null,
    /** The options sheet of a product. */
    val picks: OptionPicks? = null,
    /** The draft line whose note is edited. */
    val noteKey: String? = null,
)

/** The menu of the open table: each tap adds to the draft of this device, nothing leaves it. */
@HiltViewModel
class MenuViewModel
    @Inject
    constructor(
        private val session: TableSession,
        private val store: MenuStore,
        private val feedback: Feedback,
        private val toasts: ToastStore,
        private val preferences: DevicePreferences,
    ) : ViewModel() {
        private val state = MutableStateFlow(MenuUi())
        private var table = 0

        val ui: StateFlow<MenuUi> = state.asStateFlow()
        val menu: StateFlow<MenuState> = store.menu
        val order: StateFlow<TableState> = session.table

        /** The menu of table [number]: the category stays for this visit of the table only. */
        fun open(number: Int) {
            state.value = MenuUi(category = state.value.category.takeIf { number == table })
            table = number
            session.open(number)
        }

        fun change(change: (MenuUi) -> MenuUi) = state.update(change)

        fun retry() = store.retry()

        /** A tap on a product: adds one, or opens its options. */
        fun tap(entry: MenuEntry) {
            val product = entry.product
            when {
                product.soldOut ->
                    toasts.success(UiText(R.string.hh_menu_sold_out_toast, product.names.shown(preferences.language.value)))
                product.groups.isEmpty() -> add(NewLine(product.id, 1, emptyList(), null))
                else -> state.update { it.copy(picks = OptionPicks(entry)) }
            }
        }

        /** The Ajouter button of the options. */
        fun addPicks() {
            val picks = state.value.picks?.takeIf { it.isComplete } ?: return
            state.update { it.copy(picks = null) }
            add(picks.line())
        }

        fun setQuantity(
            key: String,
            quantity: Int,
        ) = edit(added = false) { client, number -> client.draftSetQuantity(number, key, quantity) }

        fun setNote(
            key: String,
            note: String?,
        ) {
            state.update { it.copy(noteKey = null) }
            edit(added = false) { client, number -> client.draftSetNote(number, key, note) }
        }

        private fun add(line: NewLine) = edit(added = true) { client, number -> client.draftAdd(number, line) }

        private fun edit(
            added: Boolean,
            change: (HandheldClientInterface, Int) -> DraftView,
        ) {
            viewModelScope.launch {
                when (val answer = session.edit(change)) {
                    is Answer.Ok -> if (added) feedback.added()
                    is Answer.Failed -> toasts.error(errorText(answer.error))
                }
            }
        }
    }
