package dev.nuagemagique.pilipos.waiter.nav

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import javax.inject.Inject
import javax.inject.Singleton

/** Where a logged-in person is. */
sealed interface Place {
    data object Tables : Place

    data class Order(
        val table: Int,
    ) : Place

    data class Menu(
        val table: Int,
    ) : Place
}

/**
 * The three places of the service. In memory only: after the end of the process a login is needed anyway, and what
 * must survive (drafts, payments, prints) is in the client core.
 */
@Singleton
class Navigator
    @Inject
    constructor() {
        private val state = MutableStateFlow<Place>(Place.Tables)
        val place: StateFlow<Place> = state.asStateFlow()

        private var left: Pair<String, Place>? = null

        fun go(place: Place) {
            state.value = place
        }

        /** Leaves [from] for [to]; nothing when the person is somewhere else by now. */
        fun leave(
            from: Place,
            to: Place = Place.Tables,
        ) {
            state.compareAndSet(from, to)
        }

        /** The screen locks while [name] works. */
        fun locked(name: String) {
            left = name to state.value
            state.value = Place.Tables
        }

        /** [name] logs in: back to the table when it is the same person. */
        fun loggedIn(name: String) {
            state.value = left?.takeIf { it.first == name }?.second ?: Place.Tables
            left = null
        }
    }
