@file:Suppress("MatchingDeclarationName")

package dev.nuagemagique.pilipos.waiter.feature.account

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.waiter.BuildConfig
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.core.Provider
import dev.nuagemagique.pilipos.waiter.core.StaffRole
import dev.nuagemagique.pilipos.waiter.core.StatusView
import dev.nuagemagique.pilipos.waiter.core.UserView
import dev.nuagemagique.pilipos.waiter.data.AppState
import dev.nuagemagique.pilipos.waiter.feature.login.initialOf
import dev.nuagemagique.pilipos.waiter.feature.login.roleText
import dev.nuagemagique.pilipos.waiter.i18n.AppLanguage
import dev.nuagemagique.pilipos.waiter.i18n.txt
import dev.nuagemagique.pilipos.waiter.printer.PrinterState
import dev.nuagemagique.pilipos.waiter.ui.components.Avatar
import dev.nuagemagique.pilipos.waiter.ui.components.Dot
import dev.nuagemagique.pilipos.waiter.ui.components.Hairline
import dev.nuagemagique.pilipos.waiter.ui.components.LanguageChoice
import dev.nuagemagique.pilipos.waiter.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.waiter.ui.components.Sheet
import dev.nuagemagique.pilipos.waiter.ui.components.SideButton
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme

/** What the account sheet can ask for. */
class AccountActions(
    val onLanguage: (AppLanguage) -> Unit = {},
    val onPayments: () -> Unit = {},
    val onLock: () -> Unit = {},
    val onForget: () -> Unit = {},
    val onClose: () -> Unit = {},
)

/** Who works here and how the device does (S1). */
@Composable
fun AccountSheet(
    user: UserView,
    app: AppState,
    check: DeviceCheck,
    unfinished: Int,
    language: AppLanguage,
    actions: AccountActions,
) {
    Sheet(
        title = user.name,
        onDismiss = actions.onClose,
        footer = {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                SideButton(txt(R.string.hh_close), actions.onClose, Modifier.weight(1f))
                SideButton(txt(R.string.hh_account_lock), actions.onLock, Modifier.weight(1f).testTag("lock"), icon = Icons.Outlined.Lock)
            }
        },
    ) {
        Column(
            Modifier.verticalScroll(rememberScrollState()).padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Person(user)
            LanguageChoice(language, actions.onLanguage)
            StateRows(app, check, unfinished, actions.onPayments)
            app.status?.let { DeviceLine(it) }
            if (user.role == StaffRole.ADMIN) {
                SideButton(
                    txt(R.string.hh_account_forget),
                    actions.onForget,
                    Modifier.fillMaxWidth().testTag("forget"),
                    PiliButtonVariant.DangerOutline,
                )
            }
        }
    }
}

@Composable
private fun Person(user: UserView) {
    val type = PiliTheme.typography
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
        Avatar(initialOf(user.name), 48.dp)
        Column {
            Text(user.name, style = type.body.copy(fontSize = 22.sp, fontWeight = type.weightBold), color = PiliTheme.colors.textPrimary)
            Text(txt(roleText(user.role)), style = type.body.copy(fontSize = 16.sp), color = PiliTheme.colors.textSecondary)
        }
    }
}

@Composable
private fun StateRows(
    app: AppState,
    check: DeviceCheck,
    unfinished: Int,
    onPayments: () -> Unit,
) {
    val connected = txt(R.string.hh_status_ok)
    val down = txt(R.string.hh_status_down)
    Column(Modifier.background(PiliTheme.colors.bgPrimary, RoundedCornerShape(PiliTheme.dimens.radiusMd))) {
        StateRow(txt(R.string.hh_status_pos), if (app.online) connected else down, app.online)
        // Without the till nobody knows how the FDM does.
        val fdm = app.online && app.fdmConnected
        StateRow(txt(R.string.hh_status_fdm), if (fdm) connected else down, fdm)
        StateRow(txt(R.string.hh_status_printer), txt(printerText(check.printer)), check.printer?.let { it == PrinterState.READY })
        StateRow(txt(R.string.hh_status_payment), txt(paymentText(app.status?.provider, check.paymentApp)), check.paymentApp)
        if (unfinished > 0) {
            StateRow(
                txt(R.string.hh_pay_open_list),
                unfinished.toString(),
                good = false,
                modifier = Modifier.clickable(onClick = onPayments).testTag("unfinished"),
                last = true,
            )
        }
    }
}

private fun printerText(state: PrinterState?): Int =
    when (state) {
        null -> R.string.hh_loading
        PrinterState.READY -> R.string.hh_status_paper_ok
        PrinterState.NO_PAPER -> R.string.hh_status_no_paper
        PrinterState.COVER_OPEN -> R.string.hh_status_cover_open
        PrinterState.OVERHEATED -> R.string.hh_status_overheated
        PrinterState.UNAVAILABLE -> R.string.hh_status_down
    }

private fun paymentText(
    provider: Provider?,
    installed: Boolean?,
): Int =
    when {
        installed == false -> R.string.hh_status_payment_missing
        provider == Provider.WORLDLINE_TAP -> R.string.hh_status_payment_worldline
        provider == Provider.SIMULATOR -> R.string.hh_status_payment_simulator
        provider == Provider.NONE -> R.string.hh_status_payment_none
        else -> R.string.hh_loading
    }

/** One part and its state; [good] null shows no dot: off, or not known yet. */
@Composable
private fun StateRow(
    label: String,
    state: String,
    good: Boolean?,
    modifier: Modifier = Modifier,
    last: Boolean = false,
) {
    val colors = PiliTheme.colors
    val type = PiliTheme.typography
    Row(
        modifier.fillMaxWidth().heightIn(min = 56.dp).padding(horizontal = 16.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        // The label keeps its width; a long state wraps on its side.
        Text(label, style = type.body.copy(fontSize = 16.sp), color = colors.textPrimary)
        Row(
            Modifier.weight(1f),
            horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (good != null) Dot(if (good) colors.accentSuccess else colors.accentDanger)
            Text(state, style = type.label, color = colors.textPrimary, textAlign = TextAlign.End)
        }
    }
    if (!last) Hairline()
}

@Composable
private fun DeviceLine(status: StatusView) {
    val type = PiliTheme.typography
    val version = txt(R.string.hh_account_version, BuildConfig.VERSION_NAME)
    Text(
        buildAnnotatedString {
            append("${status.deviceName} · ")
            withStyle(SpanStyle(fontFamily = type.familyFigures)) { append(status.hardwareId) }
            append(" · $version")
        },
        style = type.body.copy(fontSize = 14.sp, lineHeight = 19.sp),
        color = PiliTheme.colors.textSecondary,
    )
}
