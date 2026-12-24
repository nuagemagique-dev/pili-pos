package dev.nuagemagique.pilipos.waiter.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.i18n.UiText
import dev.nuagemagique.pilipos.waiter.i18n.txt
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme

/** The weight of a banner. */
enum class BannerTone { DANGER, WARNING, TRAINING }

/** What the button of a banner opens. */
enum class BannerAction { VIEW_PAYMENT, PRINT_TICKET }

/** The one line under the header. */
data class BannerState(
    val text: UiText,
    val tone: BannerTone,
    val action: BannerAction? = null,
)

/** A banner of at least 48 dp under the header. Its text says what to do, the colour only adds weight. */
@Composable
fun Banner(
    banner: BannerState,
    onAction: (BannerAction) -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = PiliTheme.colors
    val type = PiliTheme.typography
    val training = banner.tone == BannerTone.TRAINING
    val fill =
        when (banner.tone) {
            BannerTone.DANGER -> colors.accentDanger
            BannerTone.WARNING -> colors.accentWarning
            BannerTone.TRAINING -> colors.accentTraining
        }
    Row(
        modifier
            .fillMaxWidth()
            .background(fill)
            .heightIn(min = 48.dp)
            .padding(horizontal = 16.dp, vertical = if (banner.action == null) 7.dp else 0.dp)
            .semantics { liveRegion = LiveRegionMode.Polite }
            .testTag("banner"),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (!training) Mark(fill)
        Text(
            txt(banner.text),
            modifier = Modifier.weight(1f),
            style =
                type.body.copy(
                    fontSize = if (training) 18.sp else 15.sp,
                    lineHeight = if (training) 22.sp else 20.sp,
                    fontWeight = type.weightBold,
                ),
            color = if (training) colors.textPrimary else colors.textOnAccent,
        )
        banner.action?.let { action ->
            val caption = if (action == BannerAction.VIEW_PAYMENT) R.string.hh_pay_view else R.string.hh_ticket_print
            SmallButton(txt(caption), { onAction(action) }, Modifier.testTag("banner_action"))
        }
    }
}

@Composable
private fun Mark(fill: Color) {
    val type = PiliTheme.typography
    Box(Modifier.size(24.dp).background(PiliTheme.colors.textOnAccent, CircleShape), contentAlignment = Alignment.Center) {
        Text("!", style = type.body.copy(fontSize = 16.sp, lineHeight = 18.sp, fontWeight = type.weightHeavy), color = fill)
    }
}

/** The strip of a test build, above any banner and always there: no card is charged. */
@Composable
fun SimulatorStrip() {
    val type = PiliTheme.typography
    Box(
        Modifier
            .fillMaxWidth()
            .height(32.dp)
            .background(PiliTheme.colors.accentInfo)
            .testTag("simulator_strip"),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            txt(R.string.hh_banner_simulator),
            style = type.body.copy(fontSize = 14.sp, fontWeight = type.weightBold),
            color = PiliTheme.colors.textOnAccent,
            textAlign = TextAlign.Center,
            maxLines = 1,
        )
    }
}
