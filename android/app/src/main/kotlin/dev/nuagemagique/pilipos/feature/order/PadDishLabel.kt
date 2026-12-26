package dev.nuagemagique.pilipos.feature.order

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.i18n.AppLanguage
import dev.nuagemagique.pilipos.ui.format.ProductLabelMode
import dev.nuagemagique.pilipos.ui.format.bilingualName
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.MenuItem

/** Five rows of dishes fit under the row of the views at 1080 dp. */
internal val PadDishHeight = 172.dp

/**
 * The longest names of the menu ("Tokyo hot Nouilles Udon sautées au poulet croustillant") take four lines of 20 sp
 * between the code and the price.
 */
private const val PAD_NAME_LINES = 4
private val PadNameLine = 24.sp
private val PadCodeLine = 28.sp
private val CodeRowHeight = 28.dp

/** As high as the quantity badge beside it, so the name never comes down to the badge. */
private val PriceRowHeight = 32.dp

/** Allergen circles that fit beside a code of four characters; past them two and "+n". */
private const val PAD_BADGES = 3

/**
 * The texts of a dish beside the open code pad: its code on top whatever the label setting (it is what the pad asks for,
 * so it is read and learnt there), its whole name, its price at the bottom. The allergens stand beside the code and the
 * mark of a sold-out dish takes the place of the price: nothing covers the name. Without a code the top stays free.
 * Test tag: `menu_item_<id>_code`.
 */
@Composable
internal fun PadDishLabel(
    item: MenuItem,
    language: AppLanguage,
    modifier: Modifier = Modifier,
) {
    val d = PiliTheme.dimens
    val t = PiliTheme.typography
    val code = item.code?.trim().orEmpty()
    Column(
        modifier = modifier.fillMaxWidth().heightIn(min = PadDishHeight).padding(horizontal = d.spaceSm, vertical = d.spaceXs),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.SpaceBetween,
    ) {
        Row(
            modifier = Modifier.fillMaxWidth().heightIn(min = CodeRowHeight),
            horizontalArrangement = if (item.allergens.isEmpty()) Arrangement.Center else Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (code.isNotEmpty()) {
                Text(
                    text = code,
                    style = t.figure.copy(fontSize = t.sizeCode, lineHeight = PadCodeLine, fontWeight = t.weightBold),
                    color = PiliTheme.colors.textPrimary,
                    maxLines = 1,
                    modifier = Modifier.testTag("menu_item_${item.id}_code"),
                )
            }
            if (item.allergens.isNotEmpty()) {
                AllergenBadges(item.allergens, max = if (item.allergens.size > PAD_BADGES) PAD_BADGES - 1 else PAD_BADGES)
            }
        }
        Text(
            text = bilingualName(item, language, ProductLabelMode.NAME).primary,
            style = t.body.copy(fontSize = t.sizeMd, lineHeight = PadNameLine, fontWeight = t.weightBold),
            color = PiliTheme.colors.textPrimary,
            maxLines = PAD_NAME_LINES,
            overflow = TextOverflow.Ellipsis,
            textAlign = TextAlign.Center,
        )
        Box(Modifier.heightIn(min = PriceRowHeight), contentAlignment = Alignment.Center) {
            if (item.soldOut) SoldOutBadge(item.id) else ItemPrice(item)
        }
    }
}
