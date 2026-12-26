package dev.nuagemagique.pilipos.feature.webshop

import androidx.annotation.DrawableRes
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.ui.format.formatEuro
import dev.nuagemagique.pilipos.ui.scaffold.PiliLogo
import dev.nuagemagique.pilipos.ui.text.vueText
import dev.nuagemagique.pilipos.ui.theme.PiliTheme
import uniffi.pos_ffi.WebshopOrderSummary

/** The wordmark of a delivery platform. The heights differ so that the three look equally large. */
internal enum class PlatformLogo(
    @DrawableRes val drawable: Int,
    /** The name a screen reader says. */
    val label: String,
    val height: Dp,
) {
    DELIVEROO(R.drawable.ui_webshop_logo_deliveroo, "Deliveroo", 44.dp),
    UBER_EATS(R.drawable.ui_webshop_logo_uber_eats, "Uber Eats", 27.dp),
    TAKEAWAY(R.drawable.ui_webshop_logo_takeaway, "Takeaway.com", 36.dp),
}

/** Where an online order comes from, read from the `source` the engine gives. */
internal sealed interface OrderChannel {
    /** A platform with a known wordmark. */
    data class Platform(
        val logo: PlatformLogo,
    ) : OrderChannel

    /** The restaurant's own webshop. */
    data object OwnWebshop : OrderChannel

    /** Any other channel, by its [name]. */
    data class Other(
        val name: String,
    ) : OrderChannel

    companion object {
        /** The channel of [source], whatever its case (`channelLogo` and `isOwnWebshop` of `WebshopOrdersView.vue`). */
        fun of(source: String): OrderChannel {
            val name = source.lowercase()
            return when {
                "deliveroo" in name -> Platform(PlatformLogo.DELIVEROO)
                "uber" in name -> Platform(PlatformLogo.UBER_EATS)
                "takeaway" in name || "just" in name -> Platform(PlatformLogo.TAKEAWAY)
                "web" in name -> OwnWebshop
                else -> Other(source)
            }
        }
    }
}

/** The Pili wordmark is far narrower than the others, so it takes the height of the tallest. */
private val OwnLogoHeight = 44.dp
private val ChannelTextSize = 28.sp
private val NumberMaxWidth = 300.dp
private val NumberTextSize = 30.sp
private val NameTextSize = 24.sp
private val TotalTextSize = 28.sp

/**
 * The channel of an order: the wordmark of the platform, untouched (UI-PD309), the Pili logo for the restaurant's own
 * webshop, else the name of the channel.
 */
@Composable
internal fun ChannelMark(
    source: String,
    modifier: Modifier = Modifier,
) {
    val t = PiliTheme.typography
    when (val channel = OrderChannel.of(source)) {
        is OrderChannel.Platform ->
            Image(
                painter = painterResource(channel.logo.drawable),
                contentDescription = channel.logo.label,
                contentScale = ContentScale.Fit,
                modifier = modifier.height(channel.logo.height),
            )
        OrderChannel.OwnWebshop -> PiliLogo(modifier, height = OwnLogoHeight, description = vueText("webshop_own_label"))
        is OrderChannel.Other ->
            Text(
                text = channel.name,
                style = t.body.copy(fontSize = ChannelTextSize, fontWeight = t.weightBold),
                color = PiliTheme.colors.textPrimary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = modifier,
            )
    }
}

/**
 * Whose order it is: its number, the customer and the total, on the card and in the dialogs. Test tags: [tag] followed
 * by `_number`, `_customer`, `_total`.
 */
@Composable
internal fun OrderIdentity(
    order: WebshopOrderSummary,
    tag: String,
) {
    val c = PiliTheme.colors
    val t = PiliTheme.typography
    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        WebshopRules.orderNumber(order)?.let {
            Text(
                text = it,
                style = t.price.copy(fontSize = NumberTextSize),
                color = c.textPrimary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.widthIn(max = NumberMaxWidth).testTag("${tag}_number"),
            )
        }
        Text(
            text = order.customerName.orEmpty().trim(),
            style = t.body.copy(fontSize = NameTextSize),
            color = c.textPrimary,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f).testTag("${tag}_customer"),
        )
        Text(
            text = formatEuro(order.totalCents),
            style = t.price.copy(fontSize = TotalTextSize),
            color = c.textPrimary,
            maxLines = 1,
            modifier = Modifier.testTag("${tag}_total"),
        )
    }
}
