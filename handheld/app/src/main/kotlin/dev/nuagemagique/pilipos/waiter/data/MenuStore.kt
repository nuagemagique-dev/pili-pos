package dev.nuagemagique.pilipos.waiter.data

import dev.nuagemagique.pilipos.waiter.core.ErrorView
import dev.nuagemagique.pilipos.waiter.core.MenuCategory
import dev.nuagemagique.pilipos.waiter.core.MenuProduct
import dev.nuagemagique.pilipos.waiter.core.MenuView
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

/** A product with the category it is shown in. */
data class MenuEntry(
    val product: MenuProduct,
    val category: MenuCategory,
)

/** The menu as last read. */
data class MenuState(
    val menu: MenuView? = null,
    val error: ErrorView? = null,
    /** When [menu] came from the till, in epoch milliseconds; 0 when unknown. */
    val loadedAt: Long = 0L,
) {
    /** Every product by its id. */
    val entries: Map<Long, MenuEntry> =
        menu
            ?.categories
            .orEmpty()
            .flatMap { category -> category.products.map { it.id to MenuEntry(it, category) } }
            .toMap()
}

/** Reads the menu after a login and each time the till says it changed. */
@Singleton
class MenuStore
    @Inject
    constructor(
        private val store: AppStore,
        private val preferences: DevicePreferences,
        @param:ApplicationScope private val scope: CoroutineScope,
    ) {
        private val state = MutableStateFlow(MenuState(loadedAt = preferences.menuLoadedAt))
        val menu: StateFlow<MenuState> = state.asStateFlow()

        init {
            scope.launch {
                combine(store.app, store.menuTick) { app, tick -> (app.user != null) to tick }
                    .distinctUntilChanged()
                    .collect { (loggedIn, _) -> if (loggedIn) reload() }
            }
        }

        fun retry() {
            scope.launch { reload() }
        }

        suspend fun reload() {
            when (val answer = store.ask { it.menu() }) {
                is Answer.Ok -> {
                    if (!answer.value.stale) preferences.menuLoadedAt = System.currentTimeMillis()
                    state.value = MenuState(answer.value, loadedAt = preferences.menuLoadedAt)
                }
                is Answer.Failed -> state.update { it.copy(error = answer.error) }
            }
        }
    }
