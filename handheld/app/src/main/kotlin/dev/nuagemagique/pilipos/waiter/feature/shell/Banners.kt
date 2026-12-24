package dev.nuagemagique.pilipos.waiter.feature.shell

import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.core.PaymentView
import dev.nuagemagique.pilipos.waiter.core.Phase
import dev.nuagemagique.pilipos.waiter.data.AppState
import dev.nuagemagique.pilipos.waiter.i18n.UiText
import dev.nuagemagique.pilipos.waiter.ui.components.BannerAction
import dev.nuagemagique.pilipos.waiter.ui.components.BannerState
import dev.nuagemagique.pilipos.waiter.ui.components.BannerTone
import dev.nuagemagique.pilipos.waiter.ui.components.Light
import dev.nuagemagique.pilipos.waiter.ui.format.formatEuro

/** The light of the header: the worst state wins. */
internal fun lightOf(app: AppState): Light =
    when {
        !app.online -> Light.OFFLINE
        !app.fdmConnected -> Light.FDM_DOWN
        else -> Light.OK
    }

/** What stops the service, in the order of UX section 1; nothing before a till is linked. */
internal fun urgentBanner(app: AppState): BannerState? =
    when {
        app.phase == null || app.phase is Phase.Unpaired -> null
        !app.online -> BannerState(UiText(R.string.hh_banner_offline), BannerTone.DANGER)
        app.training -> BannerState(UiText(R.string.hh_banner_training), BannerTone.TRAINING)
        !app.fdmConnected -> BannerState(UiText(R.string.hh_banner_fdm), BannerTone.DANGER)
        else -> null
    }

/** What is left to do, then the lock that comes. */
internal fun laterBanner(
    unfinished: List<PaymentView>,
    ticketWaiting: Boolean,
    idleSeconds: Int?,
    labelOf: (Int) -> String,
): BannerState? {
    val payment = unfinished.firstOrNull()
    return when {
        payment != null -> {
            val text = UiText(R.string.hh_pay_open_banner, labelOf(payment.table), formatEuro(payment.amountCents))
            BannerState(text, BannerTone.WARNING, BannerAction.VIEW_PAYMENT)
        }
        ticketWaiting -> BannerState(UiText(R.string.hh_ticket_waiting_banner), BannerTone.WARNING, BannerAction.PRINT_TICKET)
        idleSeconds != null -> BannerState(UiText(R.string.hh_idle_warning, idleSeconds.toString()), BannerTone.WARNING)
        else -> null
    }
}
