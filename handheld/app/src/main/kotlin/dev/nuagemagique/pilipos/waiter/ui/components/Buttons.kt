package dev.nuagemagique.pilipos.waiter.ui.components

import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme

/** Height of the main button (UX section 1). */
val MainButtonHeight = 64.dp

/** Height of every other button. */
val SideButtonHeight = 56.dp

/** Height of the small ones: line actions, chips, icons. */
val SmallButtonHeight = 48.dp

/** The one main action, in Volt, at the bottom of the screen. */
@Composable
fun MainButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    val guard = LocalInputGuard.current
    PiliButton(
        onClick = { if (guard.accepts()) onClick() },
        modifier = modifier.height(MainButtonHeight),
        variant = PiliButtonVariant.Primary,
        enabled = enabled,
    ) { ButtonText(text, 19.sp) }
}

/** Any other action of a screen. */
@Composable
fun SideButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    variant: PiliButtonVariant = PiliButtonVariant.Secondary,
    enabled: Boolean = true,
    tall: Boolean = false,
    icon: ImageVector? = null,
) {
    val guard = LocalInputGuard.current
    PiliButton(
        onClick = { if (guard.accepts()) onClick() },
        modifier = modifier.height(if (tall) MainButtonHeight else SideButtonHeight),
        variant = variant,
        enabled = enabled,
    ) {
        if (icon != null) Icon(icon, contentDescription = null, modifier = Modifier.size(22.dp))
        ButtonText(text, 17.sp)
    }
}

/** An action inside a line, a banner or a sheet. */
@Composable
fun SmallButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    variant: PiliButtonVariant = PiliButtonVariant.Secondary,
    icon: ImageVector? = null,
) {
    PiliButton(
        onClick = onClick,
        modifier = modifier.height(SmallButtonHeight).defaultMinSize(minWidth = SmallButtonHeight),
        variant = variant,
    ) {
        if (icon != null) Icon(icon, contentDescription = null, modifier = Modifier.size(20.dp))
        ButtonText(text, 16.sp)
    }
}

/** The caption of a button; a figure in it keeps the text font, as the labels are short. */
@Composable
internal fun ButtonText(
    text: String,
    size: TextUnit,
) {
    val style: TextStyle = PiliTheme.typography.body.copy(fontSize = size, fontWeight = PiliTheme.typography.weightBold)
    Text(
        text,
        style = style,
        color = LocalContentColor.current,
        textAlign = TextAlign.Center,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
    )
}
