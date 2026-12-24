package dev.nuagemagique.pilipos.waiter.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.i18n.txt
import dev.nuagemagique.pilipos.waiter.ui.feedback.Toast
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme

/** The message under the header. An error stays until it is tapped; any other lets the taps through. */
@Composable
fun ToastOverlay(
    toast: Toast?,
    onDismiss: (Long) -> Unit,
) {
    if (toast == null) return
    val colors = PiliTheme.colors
    val type = PiliTheme.typography
    val shape = RoundedCornerShape(PiliTheme.dimens.radiusMd)
    Row(
        Modifier
            .fillMaxWidth()
            .padding(start = 16.dp, end = 16.dp, top = PiliTheme.dimens.headerHeight + 8.dp)
            .shadow(12.dp, shape)
            .clip(shape)
            .background(colors.bgSurface)
            .then(if (toast.error) Modifier.clickable { onDismiss(toast.id) } else Modifier)
            .height(IntrinsicSize.Min)
            .heightIn(min = 56.dp)
            .semantics { liveRegion = LiveRegionMode.Polite }
            .testTag("toast"),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.width(4.dp).fillMaxHeight().background(if (toast.error) colors.accentDanger else colors.accentSuccess))
        Column(Modifier.weight(1f).padding(horizontal = 16.dp, vertical = 10.dp)) {
            Text(txt(toast.text), style = type.label, color = colors.textPrimary)
            if (toast.error) {
                Text(txt(R.string.hh_toast_dismiss), style = type.body.copy(fontSize = 14.sp), color = colors.textSecondary)
            }
        }
    }
}
