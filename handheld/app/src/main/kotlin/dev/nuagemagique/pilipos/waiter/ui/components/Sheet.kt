package dev.nuagemagique.pilipos.waiter.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.i18n.txt
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme

private const val SCRIM_ALPHA = 0.77f

/** A sheet from the bottom over the screen, at most 640 dp high. A tap beside it or back closes it. */
@Composable
fun Sheet(
    title: String,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
    footer: @Composable () -> Unit,
    content: @Composable ColumnScope.() -> Unit,
) {
    val colors = PiliTheme.colors
    GuardInput(title)
    BackPress(onBack = onDismiss)
    Box(modifier.fillMaxSize().testTag("sheet"), contentAlignment = Alignment.BottomCenter) {
        Box(
            Modifier
                .fillMaxSize()
                .background(colors.bgPrimary.copy(alpha = SCRIM_ALPHA))
                .pointerInput(onDismiss) { detectTapGestures { onDismiss() } },
        )
        Column(
            Modifier
                .fillMaxWidth()
                .heightIn(max = 640.dp)
                .semantics { paneTitle = title }
                .background(colors.bgSecondary, RoundedCornerShape(topStart = 16.dp, topEnd = 16.dp))
                .pointerInput(Unit) { detectTapGestures { } },
        ) {
            Column(Modifier.weight(1f, fill = false), content = content)
            Footer { footer() }
        }
    }
}

/** The title of a sheet with a line under it. */
@Composable
fun SheetTitle(
    title: String,
    detail: String? = null,
) {
    val type = PiliTheme.typography
    Column(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 8.dp)) {
        Text(title, style = type.body.copy(fontSize = 22.sp, fontWeight = type.weightBold), color = PiliTheme.colors.textPrimary)
        if (detail != null) Text(detail, style = type.body.copy(fontSize = 16.sp), color = PiliTheme.colors.textSecondary)
    }
}

/** A question with two answers. [destructive] makes the yes red. */
@Composable
fun ConfirmSheet(
    title: String,
    text: String,
    confirm: String,
    onConfirm: () -> Unit,
    onCancel: () -> Unit,
    destructive: Boolean = false,
) {
    Sheet(
        title = title,
        onDismiss = onCancel,
        footer = {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                SideButton(txt(R.string.hh_back), onCancel, Modifier.weight(1f).testTag("confirm_cancel"), tall = !destructive)
                if (destructive) {
                    SideButton(confirm, onConfirm, Modifier.weight(1f).testTag("confirm_ok"), PiliButtonVariant.Danger)
                } else {
                    MainButton(confirm, onConfirm, Modifier.weight(1f).testTag("confirm_ok"))
                }
            }
        },
    ) {
        SheetTitle(title)
        Text(
            text,
            modifier = Modifier.padding(start = 16.dp, end = 16.dp, bottom = 20.dp),
            style = PiliTheme.typography.body,
            color = PiliTheme.colors.textPrimary,
        )
    }
}
