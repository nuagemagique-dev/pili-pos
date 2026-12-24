package dev.nuagemagique.pilipos.waiter.ui.theme

import androidx.compose.runtime.Immutable
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.sp

/** The Pili type tokens of the till app (system fonts, PD203). The font scale is fixed at 1, see [WaiterDensity]. */
@Immutable
data class PiliTypography(
    /** 14 sp. */
    val sizeXs: TextUnit = 14.sp,
    /** 16 sp. */
    val sizeSm: TextUnit = 16.sp,
    /** 18 sp. */
    val sizeMd: TextUnit = 18.sp,
    /** 22 sp. */
    val sizeLg: TextUnit = 22.sp,
    /** 30 sp. */
    val sizeXl: TextUnit = 30.sp,
    /** 20 sp: prices. */
    val sizePrice: TextUnit = 20.sp,
    /** Weight 400 (Normal). */
    val weightNormal: FontWeight = FontWeight.Normal,
    /** Weight 700 (Bold). */
    val weightBold: FontWeight = FontWeight.Bold,
    /** Weight 800 (ExtraBold). */
    val weightHeavy: FontWeight = FontWeight.ExtraBold,
    /** Text family (system font for now). */
    val familyText: FontFamily = FontFamily.Default,
    /** Chinese family (system font for now). */
    val familyZh: FontFamily = FontFamily.Default,
    /** Family of every figure (monospace for now). */
    val familyFigures: FontFamily = FontFamily.Monospace,
    /** Brand family (system font for now). */
    val familyBrand: FontFamily = FontFamily.Default,
) {
    /** Regular body text. */
    val body: TextStyle
        get() = TextStyle(fontFamily = familyText, fontSize = sizeMd, fontWeight = weightNormal)

    /** Small bold label (button captions, field names). */
    val label: TextStyle
        get() = TextStyle(fontFamily = familyText, fontSize = sizeSm, fontWeight = weightBold)

    /** Screen and section title. */
    val title: TextStyle
        get() = TextStyle(fontFamily = familyText, fontSize = sizeXl, fontWeight = weightHeavy)

    /** A price: monospace figures, bold. */
    val price: TextStyle
        get() = TextStyle(fontFamily = familyFigures, fontSize = sizePrice, fontWeight = weightBold)

    /** Any other figure (quantities, counters, amounts): monospace, regular. */
    val figure: TextStyle
        get() = TextStyle(fontFamily = familyFigures, fontSize = sizeMd, fontWeight = weightNormal)
}
