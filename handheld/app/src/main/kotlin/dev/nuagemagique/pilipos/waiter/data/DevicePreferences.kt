package dev.nuagemagique.pilipos.waiter.data

import android.content.Context
import androidx.core.content.edit
import dagger.hilt.android.qualifiers.ApplicationContext
import dev.nuagemagique.pilipos.waiter.i18n.AppLanguage
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import javax.inject.Inject
import javax.inject.Singleton

/** What this device remembers besides the client core: how it shows things, never an order or a payment. */
@Singleton
class DevicePreferences
    @Inject
    constructor(
        @ApplicationContext context: Context,
    ) {
        private val preferences = context.getSharedPreferences("waiter", Context.MODE_PRIVATE)
        private val state = MutableStateFlow(AppLanguage.fromCode(preferences.getString(LANGUAGE, null)))

        /** The language of the device. Not of the person: a `staff_id` changes at each start of the till (UX section 10). */
        val language: StateFlow<AppLanguage> = state.asStateFlow()

        /** When the menu last came from the till, in epoch milliseconds; 0 when unknown. */
        var menuLoadedAt: Long
            get() = preferences.getLong(MENU_LOADED_AT, 0L)
            set(value) = preferences.edit { putLong(MENU_LOADED_AT, value) }

        fun choose(language: AppLanguage) {
            state.value = language
            preferences.edit { putString(LANGUAGE, language.code) }
        }

        private companion object {
            const val LANGUAGE = "language"
            const val MENU_LOADED_AT = "menu_loaded_at"
        }
    }
