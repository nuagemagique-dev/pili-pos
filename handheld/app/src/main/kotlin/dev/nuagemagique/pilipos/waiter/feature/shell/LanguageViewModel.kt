package dev.nuagemagique.pilipos.waiter.feature.shell

import androidx.lifecycle.ViewModel
import dagger.hilt.android.lifecycle.HiltViewModel
import dev.nuagemagique.pilipos.waiter.data.DevicePreferences
import dev.nuagemagique.pilipos.waiter.i18n.AppLanguage
import javax.inject.Inject

/** The language buttons of the login screen. */
@HiltViewModel
class LanguageViewModel
    @Inject
    constructor(
        private val preferences: DevicePreferences,
    ) : ViewModel() {
        fun choose(language: AppLanguage) = preferences.choose(language)
    }
