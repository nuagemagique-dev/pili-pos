@file:Suppress("MatchingDeclarationName")

package dev.nuagemagique.pilipos.waiter.ui.components

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme

/** What every screen shows around its own content. */
data class Shell(
    val light: Light = Light.OK,
    /** The initial of the person, null before the login. */
    val initial: String? = null,
    /** Offline, training mode, FDM down: before the state of the table. */
    val urgent: BannerState? = null,
    /** A payment or a ticket to finish, the idle warning: after the state of the table. */
    val later: BannerState? = null,
    val simulator: Boolean = false,
    val onAccount: () -> Unit = {},
    val onBanner: (BannerAction) -> Unit = {},
)

/** A full screen: [header], the strip of a test build, the banner, the [content] and the [footer] with the buttons. */
@Composable
fun Screen(
    shell: Shell,
    header: @Composable () -> Unit,
    modifier: Modifier = Modifier,
    tableState: BannerState? = null,
    footer: (@Composable ColumnScope.() -> Unit)? = null,
    content: @Composable ColumnScope.() -> Unit,
) {
    Column(modifier.fillMaxSize().background(PiliTheme.colors.bgPrimary)) {
        header()
        if (shell.simulator) SimulatorStrip()
        // One at a time, the first that applies (UX section 1, "Banners").
        (shell.urgent ?: tableState ?: shell.later)?.let { Banner(it, shell.onBanner) }
        Column(Modifier.weight(1f).fillMaxWidth(), content = content)
        if (footer != null) Footer(footer)
    }
}

/** The buttons at the bottom, within reach of the thumb. */
@Composable
fun Footer(content: @Composable ColumnScope.() -> Unit) {
    val colors = PiliTheme.colors
    Column(Modifier.fillMaxWidth().background(colors.bgSecondary)) {
        Hairline()
        Column(
            Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
            content = content,
        )
    }
}

/** A one dp line in the border colour. */
@Composable
fun Hairline() {
    Box(Modifier.fillMaxWidth().height(1.dp).background(PiliTheme.colors.border))
}

/** A grey block in place of something that loads; nothing to touch. */
@Composable
fun Skeleton(
    height: Dp,
    modifier: Modifier = Modifier,
) {
    val shape = RoundedCornerShape(PiliTheme.dimens.radiusMd)
    Box(modifier.height(height).alpha(SKELETON_ALPHA).background(PiliTheme.colors.bgSurface, shape))
}

private const val SKELETON_ALPHA = 0.6f

/** The red text of a refusal above the buttons. */
@Composable
fun ErrorLine(text: String) {
    val type = PiliTheme.typography
    Text(
        text,
        modifier = Modifier.fillMaxWidth().testTag("error"),
        style = type.body.copy(fontSize = 16.sp, fontWeight = type.weightBold),
        color = PiliTheme.colors.accentDanger,
        textAlign = TextAlign.Center,
    )
}

/** The back button and gesture. */
@Composable
fun BackPress(
    enabled: Boolean = true,
    onBack: () -> Unit,
) = BackHandler(enabled, onBack)
