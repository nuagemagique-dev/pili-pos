package dev.nuagemagique.pilipos.waiter.feature.order

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.core.Provider
import dev.nuagemagique.pilipos.waiter.core.TableBusy
import dev.nuagemagique.pilipos.waiter.core.TableView
import dev.nuagemagique.pilipos.waiter.data.MenuState
import dev.nuagemagique.pilipos.waiter.data.TableState
import dev.nuagemagique.pilipos.waiter.i18n.UiText
import dev.nuagemagique.pilipos.waiter.i18n.errorText
import dev.nuagemagique.pilipos.waiter.i18n.txt
import dev.nuagemagique.pilipos.waiter.ui.components.BannerAction
import dev.nuagemagique.pilipos.waiter.ui.components.BannerState
import dev.nuagemagique.pilipos.waiter.ui.components.BannerTone
import dev.nuagemagique.pilipos.waiter.ui.components.CenterState
import dev.nuagemagique.pilipos.waiter.ui.components.CenterText
import dev.nuagemagique.pilipos.waiter.ui.components.CenterTitle
import dev.nuagemagique.pilipos.waiter.ui.components.Lead
import dev.nuagemagique.pilipos.waiter.ui.components.Screen
import dev.nuagemagique.pilipos.waiter.ui.components.Shell
import dev.nuagemagique.pilipos.waiter.ui.components.SideButton
import dev.nuagemagique.pilipos.waiter.ui.components.Skeleton
import dev.nuagemagique.pilipos.waiter.ui.components.Spinner
import dev.nuagemagique.pilipos.waiter.ui.components.WaiterHeader
import dev.nuagemagique.pilipos.waiter.ui.components.WarnBox
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme

private const val GREY_ROWS = 4

/** What the order screen shows, besides its [Shell]. */
data class OrderUi(
    val table: TableState,
    val menu: MenuState = MenuState(),
    val desk: DeskState = DeskState(),
    val canCharge: Boolean = false,
    val training: Boolean = false,
    /** Null while the till has not said it. */
    val provider: Provider? = null,
)

/** What the order screen can ask for. */
@Suppress("LongParameterList")
class OrderActions(
    val onBack: () -> Unit = {},
    val onAdd: () -> Unit = {},
    val onSend: () -> Unit = {},
    val onUnlock: () -> Unit = {},
    val onBill: () -> Unit = {},
    val onPay: () -> Unit = {},
    val onClear: () -> Unit = {},
    val onUnderstood: () -> Unit = {},
    val onRetry: () -> Unit = {},
    val onQuantity: (String, Int) -> Unit = { _, _ -> },
    val onNote: (String) -> Unit = {},
)

/** The order of a table: check and send (O1), then bill and pay (O2), with their refusals (O3, O4, E1 to E4). */
@Composable
fun OrderScreen(
    shell: Shell,
    ui: OrderUi,
    actions: OrderActions,
) {
    val view = ui.table.view
    val rights = rightsOf(view?.card?.busy, ui.canCharge, ui.training, ui.provider)
    Screen(
        shell = shell,
        tableState = view?.let(::busyBanner),
        header = {
            WaiterHeader(
                txt(R.string.hh_table, ui.table.label),
                subtitle = txt(R.string.hh_order_title),
                lead = Lead.BACK,
                onBack = actions.onBack,
                light = shell.light,
                initial = shell.initial,
                onAccount = shell.onAccount,
            )
        },
        footer = if (view != null && !ui.desk.billing) ({ OrderFooter(view, ui, rights, actions) }) else null,
    ) {
        when {
            ui.desk.billing ->
                CenterState {
                    Spinner()
                    CenterTitle(txt(R.string.hh_bill_working))
                    CenterText(txt(R.string.hh_table, ui.table.label), quiet = true)
                }
            view != null -> OrderBody(view, ui, rights, actions)
            ui.table.error != null ->
                CenterState {
                    CenterText(txt(errorText(ui.table.error)))
                    SideButton(txt(R.string.hh_retry), actions.onRetry, Modifier.fillMaxWidth())
                }
            else -> repeat(GREY_ROWS) { Skeleton(48.dp, Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 8.dp)) }
        }
    }
}

/** Why the table cannot be changed here (O4). */
internal fun busyBanner(view: TableView): BannerState? {
    val own = BannerAction.VIEW_PAYMENT.takeIf { view.payment != null }
    return when (view.card.busy) {
        TableBusy.ON_TILL -> BannerState(UiText(R.string.hh_order_on_till), BannerTone.WARNING)
        TableBusy.PAYMENT_IN_PROGRESS ->
            // A payment of this device is on its own banner of the shell or on the payment screen.
            BannerState(UiText(R.string.hh_order_paying_elsewhere), BannerTone.WARNING, own)
        TableBusy.PAYMENT_UNKNOWN -> BannerState(UiText(R.string.hh_order_payment_unknown), BannerTone.DANGER, own)
        null -> null
    }
}

/** The amber or red box over the lines: E3, E4 and a missing kitchen slip. */
@Composable
internal fun NoticeBox(
    title: String?,
    text: String,
    button: String? = null,
    onButton: () -> Unit = {},
) {
    Column(Modifier.padding(16.dp)) {
        WarnBox(PiliTheme.colors.accentWarning) {
            if (title != null) CenterTitle(title, 22.sp)
            CenterText(text)
            if (button != null) SideButton(button, onButton, Modifier.fillMaxWidth())
        }
    }
}
