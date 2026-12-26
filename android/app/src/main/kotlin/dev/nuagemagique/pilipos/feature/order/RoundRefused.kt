package dev.nuagemagique.pilipos.feature.order

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.ui.text.uiText
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme

private val MinHeight = 56.dp
private val EdgeWidth = 4.dp

/**
 * What "Remettre une tournée" could not add, each product with its reason, at the top of the cart: the categories and the
 * dishes stay free to order something else instead. It stays until it is tapped ([onSeen]). Test tags: `round_refused`,
 * `round_refused_<n>`.
 */
@Composable
internal fun RoundRefused(
    refused: List<String>,
    onSeen: () -> Unit,
) {
    val c = PiliTheme.colors
    val d = PiliTheme.dimens
    val t = PiliTheme.typography
    Column(
        Modifier
            .fillMaxWidth()
            .heightIn(min = MinHeight)
            .background(c.bgSurface)
            .drawBehind { drawRect(c.accentDanger, size = Size(EdgeWidth.toPx(), size.height)) }
            .clickable(role = Role.Button, onClick = onSeen)
            .semantics { liveRegion = LiveRegionMode.Polite }
            .padding(horizontal = d.spaceMd, vertical = d.spaceSm)
            .testTag("round_refused"),
    ) {
        Text(uiText(R.string.ui_order_round_refused), style = t.body.copy(fontSize = t.sizeSm), color = c.textSecondary)
        refused.forEachIndexed { index, text ->
            Text(
                text,
                style = t.body.copy(fontSize = t.sizeLg, fontWeight = t.weightBold),
                color = c.textPrimary,
                modifier = Modifier.testTag("round_refused_$index"),
            )
        }
        Text(vueText("toast_tap_to_close"), style = t.body.copy(fontSize = t.sizeSm), color = c.textSecondary)
    }
}
