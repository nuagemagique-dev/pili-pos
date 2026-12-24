package dev.nuagemagique.pilipos.platform.support

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.nuagemagique.pilipos.nav.ShellOverlay
import dev.nuagemagique.pilipos.ui.components.PiliButton
import dev.nuagemagique.pilipos.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.ui.text.PosUiRoot
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import javax.inject.Inject

/**
 * The band at the bottom of every screen, the login screen included, while a remote support session runs: the staff know
 * that someone may see or use the till, and anyone can end it there.
 */
class SupportBannerOverlay
    @Inject
    constructor(
        private val support: RemoteSupport,
    ) : ShellOverlay {
        override val order: Int = ORDER
        override val ownRow: Boolean = true

        @Composable
        override fun Content() {
            val session by support.session.collectAsStateWithLifecycle()
            val scope = rememberCoroutineScope()
            session?.let { running -> PosUiRoot { SupportBanner(running.startedBy, onStop = { scope.launch { support.stop() } }) } }
        }

        private companion object {
            const val ORDER = 900
        }
    }

/** The stateless band. Test tags: `support_banner`, `support_banner_stop`. */
@Composable
internal fun SupportBanner(
    startedBy: String?,
    onStop: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = PiliTheme.colors
    val dimens = PiliTheme.dimens
    Row(
        modifier =
            modifier
                .fillMaxWidth()
                .background(colors.accentDanger)
                .padding(horizontal = dimens.spaceMd, vertical = dimens.spaceXs)
                .semantics { liveRegion = LiveRegionMode.Polite }
                .testTag("support_banner"),
        horizontalArrangement = Arrangement.spacedBy(dimens.spaceMd, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Heartbeat()
        Text(
            text = if (startedBy == null) vueText("support_banner_anonymous") else vueText("support_banner", "name" to startedBy),
            style = PiliTheme.typography.label,
            color = colors.textOnAccent,
            modifier = Modifier.weight(1f, fill = false),
        )
        PiliButton(
            text = vueText("support_stop"),
            onClick = onStop,
            variant = PiliButtonVariant.Secondary,
            modifier = Modifier.testTag("support_banner_stop"),
        )
    }
}

/**
 * A dot that blinks once a second. Android captures a screen only when it changes: on a still screen the technician
 * waited a minute in front of a black window (D3 Pro, 2026-12-24).
 */
@Composable
private fun Heartbeat() {
    var lit by remember { mutableStateOf(true) }
    LaunchedEffect(Unit) {
        while (true) {
            delay(HEARTBEAT_MILLIS)
            lit = !lit
        }
    }
    Box(
        modifier =
            Modifier
                .size(PiliTheme.dimens.spaceSm)
                .alpha(if (lit) 1f else DIMMED)
                .background(PiliTheme.colors.textOnAccent, CircleShape),
    )
}

private const val HEARTBEAT_MILLIS = 1_000L
private const val DIMMED = 0.3f
