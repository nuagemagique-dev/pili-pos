package dev.nuagemagique.pilipos.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.ui.format.PosDateTime
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import java.time.Instant

/** Height of the banner (56 px in `LateOnlineBanner.vue`). */
private val BannerHeight = 56.dp
private val BangSize = 28.dp
private val ViewButtonHeight = 48.dp
private val ViewButtonMinWidth = 96.dp
private val TextSize = 26.sp

/**
 * `LateOnlineBanner.vue` (UX audit O3): under the header, "N commandes en ligne attendent une réponse depuis trop
 * longtemps" with a "Voir" button to the online orders board. Amber like every waiting state, with an ink button (a cyan
 * one has the same luminance as the amber and its shape disappears). The caller shows it only for a [count] above 0
 * and not on the board itself (which has its own alarm).
 * Test tags: `late_online_banner`, `late_online_text`, `late_online_view`.
 */
@Composable
fun LateOnlineBanner(
    count: Int,
    onView: () -> Unit,
    modifier: Modifier = Modifier,
) {
    OnlineBanner(if (count == 1) vueText("online_late_one") else vueText("online_late_many", "count" to count), onView, modifier)
}

/**
 * What the strip says of [count] unanswered online orders: with the time to answer by when there is only one and its
 * platform gives one ([answerBy]).
 */
@Composable
internal fun waitingOnlineText(
    count: Int,
    answerBy: Instant?,
): String =
    when {
        count != 1 -> uiText(R.string.ui_online_strip_many, "count" to count)
        answerBy != null -> uiText(R.string.ui_online_strip_one_by, "time" to PosDateTime.formatTime(answerBy))
        else -> uiText(R.string.ui_online_strip_one)
    }

/** The amber strip about the online orders, with "Voir" when [onView] leads somewhere (nowhere on the login screen). */
@Composable
internal fun OnlineBanner(
    text: String,
    onView: (() -> Unit)?,
    modifier: Modifier = Modifier,
) {
    val colors = PiliTheme.colors
    val typography = PiliTheme.typography
    Row(
        modifier =
            modifier
                .fillMaxWidth()
                .height(BannerHeight)
                .background(colors.accentWarning)
                .padding(horizontal = PiliTheme.dimens.spaceLg)
                .semantics { liveRegion = LiveRegionMode.Assertive }
                .testTag("late_online_banner"),
        horizontalArrangement = Arrangement.spacedBy(PiliTheme.dimens.spaceMd),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            modifier = Modifier.size(BangSize).clip(CircleShape).background(colors.textOnAccent),
            contentAlignment = Alignment.Center,
        ) {
            Text("!", style = typography.body.copy(fontWeight = typography.weightHeavy), color = colors.accentWarning)
        }
        Text(
            text = text,
            style = typography.body.copy(fontSize = TextSize, fontWeight = typography.weightBold),
            color = colors.textOnAccent,
            maxLines = 1,
            modifier = Modifier.weight(1f).testTag("late_online_text"),
        )
        onView?.let { ViewButton(it) }
    }
}

@Composable
private fun ViewButton(onView: () -> Unit) {
    val colors = PiliTheme.colors
    val typography = PiliTheme.typography
    Box(
        modifier =
            Modifier
                .height(ViewButtonHeight)
                .defaultMinSize(minWidth = ViewButtonMinWidth)
                .background(colors.textOnAccent, RoundedCornerShape(PiliTheme.dimens.radiusMd))
                .clickable(role = Role.Button, onClick = onView)
                .padding(horizontal = PiliTheme.dimens.spaceLg)
                .testTag("late_online_view"),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = vueText("online_late_view"),
            style = typography.body.copy(fontSize = typography.sizeLg, fontWeight = typography.weightHeavy),
            color = colors.textPrimary,
            maxLines = 1,
        )
    }
}
