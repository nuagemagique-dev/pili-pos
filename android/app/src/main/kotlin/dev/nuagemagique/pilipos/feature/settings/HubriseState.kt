package dev.nuagemagique.pilipos.feature.settings

import uniffi.pos_ffi.CatalogExportOutcome
import uniffi.pos_ffi.Channel
import uniffi.pos_ffi.OnlineOrdersStatus

/** The kind of a HubRise channel: a delivery platform (paid `APP`) or the restaurant's own webshop (paid `ONLINE`). */
internal object ChannelKind {
    const val PLATFORM: String = "platform"
    const val WEBSHOP: String = "webshop"
}

/** The payment type of a channel. */
internal object ChannelPayment {
    const val APP: String = "APP"
    const val ONLINE: String = "ONLINE"
}

/** The service charge policy of a channel. */
internal object ChargePolicy {
    const val INCLUDE: String = "include"
    const val EXCLUDE: String = "exclude"
}

/** The same channel with another kind; a platform pays `APP`, a webshop `ONLINE` (`withChange` of `HubriseSettings.vue`). */
internal fun Channel.withKind(kind: String): Channel =
    copy(kind = kind, paymentType = if (kind == ChannelKind.WEBSHOP) ChannelPayment.ONLINE else ChannelPayment.APP)

/** The same channel with another payment type. */
internal fun Channel.withPaymentType(paymentType: String): Channel = copy(paymentType = paymentType)

/** The same channel with another charge policy. */
internal fun Channel.withChargePolicy(policy: String): Channel = copy(chargePolicy = policy)

/** The state of the online orders link, as the header light (`linkState` of `HubriseSettings.vue`). */
internal enum class LinkState { OFF, OK, WARN, ERR }

/**
 * Everything the online orders panel of the settings screen draws. The orders come through pili-api (`pos.json`
 * section `pili_api`, set up by the installer): the POS never talks to HubRise itself. The menu stays the POS's own;
 * a manager sends it with the export button.
 */
internal data class HubriseUiState(
    /** True while the integration is switched on; the panel is inert otherwise. */
    val active: Boolean = false,
    /** True for a manager: only a manager sees the catalog export and the channels. */
    val isManager: Boolean = false,
    /** The link (`online_orders_status`); null until the first answer. */
    val status: OnlineOrdersStatus? = null,
    /** The refusal shown in the panel. */
    val error: String? = null,
    /** True while "Actualiser les commandes" runs. */
    val pulling: Boolean = false,
    /** True while the catalog export runs. */
    val exporting: Boolean = false,
    /** The answer of the last export pressed on this screen, for its issues. */
    val lastExport: CatalogExportOutcome? = null,
    val channels: List<Channel> = emptyList(),
    /** The text of the new channel field. */
    val newChannel: String = "",
) {
    /** True when the installation has a `pili_api` section. */
    val configured: Boolean get() = status?.configured == true

    /** Red, amber or green, as the header light. */
    val linkState: LinkState
        get() {
            val s = status ?: return LinkState.OFF
            return when {
                !s.configured -> LinkState.OFF
                s.authError || s.outbox.parked > 0 || s.failedOrders > 0 -> LinkState.ERR
                s.sync.lastError != null || s.staleOrders > 0 || (s.outbox.pending > 0 && s.outboxError != null) -> LinkState.WARN
                else -> LinkState.OK
            }
        }
}

/** One-shot effects of the online orders panel. */
internal sealed interface HubriseEffect {
    /** A channel was saved and [released] held orders were released: the online orders board reloads. */
    data class ChannelSaved(
        val released: Long,
    ) : HubriseEffect

    /** "Actualiser les commandes" read [read] orders: the online orders board reloads. */
    data class Pulled(
        val read: Long,
    ) : HubriseEffect
}
