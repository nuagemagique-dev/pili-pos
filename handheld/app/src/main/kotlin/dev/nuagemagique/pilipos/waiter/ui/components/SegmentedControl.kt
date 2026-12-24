package dev.nuagemagique.pilipos.waiter.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import dev.nuagemagique.pilipos.waiter.i18n.AppLanguage
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme

/** Equal buttons on an Ardoise strip, the chosen one in Brume, as on the till. */
@Composable
fun <T> SegmentedControl(
    options: List<Triple<T, String, String>>,
    selected: T,
    onSelect: (T) -> Unit,
    tag: String,
    modifier: Modifier = Modifier,
) {
    val colors = PiliTheme.colors
    val dimens = PiliTheme.dimens
    Row(
        modifier.fillMaxWidth().background(colors.bgSurface, RoundedCornerShape(dimens.radiusMd)).padding(dimens.spaceXs),
        horizontalArrangement = Arrangement.spacedBy(dimens.spaceXs),
    ) {
        options.forEach { (value, key, label) ->
            val active = value == selected
            Box(
                Modifier
                    .weight(1f)
                    .height(SmallButtonHeight)
                    .background(if (active) colors.selectedBg else Color.Transparent, RoundedCornerShape(dimens.radiusSm))
                    .clickable(role = Role.RadioButton) { onSelect(value) }
                    .semantics { this.selected = active }
                    .testTag(tag + "_" + key),
                contentAlignment = Alignment.Center,
            ) {
                Text(label, style = PiliTheme.typography.label, color = if (active) colors.selectedFg else colors.textPrimary, maxLines = 1)
            }
        }
    }
}

/** The three languages, each in its own words. */
@Composable
fun LanguageChoice(
    language: AppLanguage,
    onLanguage: (AppLanguage) -> Unit,
) = SegmentedControl(
    options =
        listOf(
            Triple(AppLanguage.FR, "fr", "Français"),
            Triple(AppLanguage.ZH, "zh", "中文"),
            Triple(AppLanguage.EN, "en", "English"),
        ),
    selected = language,
    onSelect = onLanguage,
    tag = "language",
)
