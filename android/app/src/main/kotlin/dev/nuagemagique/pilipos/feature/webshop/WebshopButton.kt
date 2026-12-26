package dev.nuagemagique.pilipos.feature.webshop

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.heightIn
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import dev.nuagemagique.pilipos.ui.components.PiliButton
import dev.nuagemagique.pilipos.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.ui.theme.PiliTheme

private val ButtonHeight = 72.dp

/** A button of the online orders screen: 72 dp high (more when its caption takes two lines), its caption at 22 sp. */
@Composable
internal fun WebshopButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    variant: PiliButtonVariant = PiliButtonVariant.Secondary,
    enabled: Boolean = true,
    fontSize: TextUnit = PiliTheme.typography.sizeLg,
) {
    PiliButton(onClick = onClick, modifier = modifier.heightIn(min = ButtonHeight), variant = variant, enabled = enabled) {
        Text(
            text = text,
            style = PiliTheme.typography.body.copy(fontSize = fontSize, fontWeight = PiliTheme.typography.weightBold),
            color = LocalContentColor.current,
            textAlign = TextAlign.Center,
        )
    }
}

/** A time to promise: the [time] itself in large figures under what it means ([label], "+10 min"). */
@Composable
internal fun TimeButton(
    label: String,
    time: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    variant: PiliButtonVariant = PiliButtonVariant.Secondary,
    labelSize: TextUnit = PiliTheme.typography.sizeSm,
    timeSize: TextUnit = PiliTheme.typography.sizeCode,
) {
    val t = PiliTheme.typography
    PiliButton(onClick = onClick, modifier = modifier.heightIn(min = ButtonHeight), variant = variant) {
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Text(label, style = t.body.copy(fontSize = labelSize, fontWeight = t.weightBold), color = LocalContentColor.current)
            Text(time, style = t.price.copy(fontSize = timeSize), color = LocalContentColor.current)
        }
    }
}
