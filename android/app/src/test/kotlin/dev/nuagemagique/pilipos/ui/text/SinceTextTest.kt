package dev.nuagemagique.pilipos.ui.text

import androidx.compose.material3.Text
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onChildAt
import androidx.compose.ui.test.onRoot
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.i18n.I18nTestSupport
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import java.time.Instant

/** Since when a shift runs: the time alone for today, the date with it for another day. */
@RunWith(RobolectricTestRunner::class)
class SinceTextTest {
    @get:Rule
    val compose = createComposeRule()

    private fun shows(
        since: String,
        expected: String,
        language: AppLanguage = AppLanguage.FR,
    ) {
        compose.setContent {
            // 00:30 on 19 December in Brussels: still the 18th in UTC.
            CompositionLocalProvider(LocalSinceNow provides { Instant.parse("2026-12-18T23:30:00Z") }) {
                ProvideUiText(language, I18nTestSupport.catalog()) {
                    Text(vueText("settings_on_shift_since", "time" to sinceText(since)))
                }
            }
        }
        compose.onRoot().onChildAt(0).assertTextEquals(expected)
    }

    @Test
    fun aShiftOfTodayShowsItsTimeOnly() = shows("2026-12-18T23:05:00Z", "En service depuis 00:05")

    @Test
    fun aShiftOfAnotherDayShowsItsDate() = shows("2026-12-18T18:58:00Z", "En service depuis le 18/12 à 19:58")

    @Test
    fun theDateFollowsTheLanguage() = shows("2026-12-18 18:58:00", "18/12 19:58 起上班中", AppLanguage.ZH)
}
