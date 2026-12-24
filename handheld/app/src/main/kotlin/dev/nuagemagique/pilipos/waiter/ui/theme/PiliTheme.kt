package dev.nuagemagique.pilipos.waiter.ui.theme

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.NonRestartableComposable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Density

/** Width in dp of the handheld design (UX section 1). */
const val DESIGN_WIDTH_DP: Float = 360f

/** The colours of the current [PiliTheme]. */
val LocalPiliColors = staticCompositionLocalOf { PiliColors.Standard }

/** The layout tokens of the current [PiliTheme]. */
val LocalPiliDimens = staticCompositionLocalOf { PiliDimens() }

/** The type tokens of the current [PiliTheme]. */
val LocalPiliTypography = staticCompositionLocalOf { PiliTypography() }

/**
 * Provides the Pili tokens and a dark Material 3 colour scheme mapped from them. [training] swaps the surfaces
 * for the violet training palette (UX guide section 9).
 */
@Composable
@NonRestartableComposable
fun PiliTheme(
    training: Boolean = false,
    content: @Composable () -> Unit,
) {
    val colors = if (training) PiliColors.Training else PiliColors.Standard
    val colorScheme =
        darkColorScheme(
            background = colors.bgPrimary,
            onBackground = colors.textPrimary,
            surface = colors.bgSecondary,
            onSurface = colors.textPrimary,
            surfaceVariant = colors.bgSurface,
            onSurfaceVariant = colors.textSecondary,
            primary = colors.accentPrimary,
            onPrimary = colors.textOnAccent,
            secondary = colors.selectedBg,
            onSecondary = colors.selectedFg,
            tertiary = colors.accentInfo,
            error = colors.accentDanger,
            onError = colors.textOnAccent,
            outline = colors.border,
        )
    CompositionLocalProvider(
        LocalPiliColors provides colors,
        LocalPiliDimens provides PiliDimens(),
        LocalPiliTypography provides PiliTypography(),
    ) {
        MaterialTheme(colorScheme = colorScheme, content = content)
    }
}

/** Accessors for the tokens of the current theme. */
object PiliTheme {
    /** The colours. */
    val colors: PiliColors
        @Composable @ReadOnlyComposable
        get() = LocalPiliColors.current

    /** The layout tokens. */
    val dimens: PiliDimens
        @Composable @ReadOnlyComposable
        get() = LocalPiliDimens.current

    /** The type tokens. */
    val typography: PiliTypography
        @Composable @ReadOnlyComposable
        get() = LocalPiliTypography.current
}

/** The width of the display is [DESIGN_WIDTH_DP] wide whatever the display size setting, and the font scale is 1. */
@Composable
@NonRestartableComposable
fun WaiterDensity(
    widthPx: Int,
    content: @Composable () -> Unit,
) {
    if (widthPx <= 0) {
        content()
    } else {
        CompositionLocalProvider(LocalDensity provides Density(widthPx / DESIGN_WIDTH_DP, fontScale = 1f), content = content)
    }
}
