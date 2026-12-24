package dev.nuagemagique.pilipos.waiter.ui.components

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.i18n.txt
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme

/** The worst state of the way to a signed sale: device, till, FDM. */
enum class Light(
    val word: Int,
) {
    OK(R.string.hh_status_fdm),
    FDM_DOWN(R.string.hh_status_fdm),
    OFFLINE(R.string.hh_status_pos),
}

/** What the start of the header holds. */
enum class Lead { LOGO, BACK, NOTHING }

private const val LOGO_ASPECT = 244f / 204f

/**
 * The header of every screen, 56 dp: logo or back, title and subtitle, [actions], the status light and the initial of
 * the person. A tap on the light or on the initial opens the account sheet.
 */
@Composable
fun WaiterHeader(
    title: String,
    modifier: Modifier = Modifier,
    subtitle: String? = null,
    lead: Lead = Lead.NOTHING,
    onBack: () -> Unit = {},
    light: Light? = null,
    initial: String? = null,
    onAccount: (() -> Unit)? = null,
    actions: @Composable RowScope.() -> Unit = {},
) {
    val colors = PiliTheme.colors
    Column(modifier.fillMaxWidth().background(colors.bgSecondary)) {
        Row(
            Modifier.fillMaxWidth().height(PiliTheme.dimens.headerHeight - 1.dp).padding(start = 4.dp, end = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            when (lead) {
                Lead.LOGO -> PiliLogo(Modifier.padding(horizontal = 12.dp))
                Lead.BACK -> IconSquare(Icons.AutoMirrored.Outlined.ArrowBack, txt(R.string.hh_back), onBack, Modifier.testTag("back"))
                Lead.NOTHING -> Spacer(Modifier.width(8.dp))
            }
            HeaderTitle(title, subtitle, Modifier.weight(1f))
            actions()
            if (light != null) StatusLight(light, onAccount)
            if (initial != null) Initial(initial, onAccount)
        }
        Box(Modifier.fillMaxWidth().height(1.dp).background(colors.border))
    }
}

@Composable
private fun HeaderTitle(
    title: String,
    subtitle: String?,
    modifier: Modifier,
) {
    val type = PiliTheme.typography
    Column(modifier) {
        Text(
            title,
            style = type.body.copy(fontSize = 18.sp, fontWeight = type.weightBold, lineHeight = 22.sp),
            color = PiliTheme.colors.textPrimary,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        if (subtitle != null) {
            Text(
                subtitle,
                style = type.body.copy(fontSize = 14.sp, lineHeight = 18.sp),
                color = PiliTheme.colors.textSecondary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
private fun StatusLight(
    light: Light,
    onClick: (() -> Unit)?,
) {
    val colors = PiliTheme.colors
    val state = txt(if (light == Light.OK) R.string.hh_status_ok else R.string.hh_status_down)
    Row(
        Modifier
            .height(SmallButtonHeight)
            .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
            .semantics { contentDescription = state }
            .padding(horizontal = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Dot(if (light == Light.OK) colors.accentSuccess else colors.accentDanger)
        Text(
            txt(light.word),
            style = PiliTheme.typography.body.copy(fontSize = 14.sp, fontWeight = PiliTheme.typography.weightBold),
            color = colors.textSecondary,
        )
    }
}

/** A state as a 10 dp dot; a word always stands next to it. */
@Composable
fun Dot(color: Color) {
    Box(Modifier.size(10.dp).background(color, CircleShape))
}

@Composable
private fun Initial(
    initial: String,
    onClick: (() -> Unit)?,
) {
    Box(
        Modifier
            .size(SmallButtonHeight)
            .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
            .testTag("account"),
        contentAlignment = Alignment.Center,
    ) { Avatar(initial, 36.dp) }
}

/** The initial of a person in a circle. */
@Composable
fun Avatar(
    initial: String,
    size: Dp,
    modifier: Modifier = Modifier,
    fill: Color = PiliTheme.colors.bgSurface,
) {
    val type = PiliTheme.typography
    Box(
        modifier.size(size).background(fill, CircleShape).border(1.dp, AvatarBorder, CircleShape),
        contentAlignment = Alignment.Center,
    ) {
        val textSize =
            if (size >= 48.dp) {
                20.sp
            } else if (size >= 36.dp) {
                16.sp
            } else {
                14.sp
            }
        Text(
            initial,
            style = type.body.copy(fontSize = textSize, lineHeight = textSize, fontWeight = type.weightBold),
            color = PiliTheme.colors.textPrimary,
        )
    }
}

@Suppress("MagicNumber")
private val AvatarBorder = Color(0xFF4A5157)

/** The Pili wordmark of the till app. */
@Composable
fun PiliLogo(
    modifier: Modifier = Modifier,
    height: Dp = 26.dp,
) {
    val colors = PiliTheme.colors
    Box(modifier.height(height).width(height * LOGO_ASPECT).testTag("logo")) {
        listOf(
            R.drawable.ui_logo to colors.textPrimary,
            R.drawable.ui_logo_bolt to colors.bgSecondary,
            R.drawable.ui_logo_tones to colors.accentPrimary,
        ).forEach { (id, tint) ->
            Image(painterResource(id), contentDescription = null, colorFilter = ColorFilter.tint(tint), modifier = Modifier.fillMaxSize())
        }
    }
}
