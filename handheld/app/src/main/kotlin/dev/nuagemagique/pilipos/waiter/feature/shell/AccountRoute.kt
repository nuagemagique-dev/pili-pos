package dev.nuagemagique.pilipos.waiter.feature.shell

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.hilt.navigation.compose.hiltViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.data.AppState
import dev.nuagemagique.pilipos.waiter.feature.account.AccountActions
import dev.nuagemagique.pilipos.waiter.feature.account.AccountSheet
import dev.nuagemagique.pilipos.waiter.feature.account.AccountViewModel
import dev.nuagemagique.pilipos.waiter.i18n.LocalLanguage
import dev.nuagemagique.pilipos.waiter.i18n.txt
import dev.nuagemagique.pilipos.waiter.ui.components.ConfirmSheet

/** The account sheet over any screen of the service, and the question before unlinking. */
@Composable
internal fun AccountRoute(
    root: RootViewModel,
    app: AppState,
    unfinished: Int,
    onClose: () -> Unit,
) {
    val vm: AccountViewModel = hiltViewModel()
    val check by vm.check.collectAsStateWithLifecycle()
    var forgetting by rememberSaveable { mutableStateOf(false) }
    val user = app.user ?: return
    LaunchedEffect(vm) { vm.refresh() }
    if (forgetting) {
        ConfirmSheet(
            title = txt(R.string.hh_account_forget_title),
            text = txt(R.string.hh_account_forget_text),
            confirm = txt(R.string.hh_account_forget),
            onConfirm = {
                onClose()
                vm.forget()
            },
            onCancel = { forgetting = false },
            destructive = true,
        )
        return
    }
    AccountSheet(
        user,
        app,
        check,
        unfinished,
        LocalLanguage.current,
        AccountActions(
            onLanguage = root.preferences::choose,
            onPayments = {
                onClose()
                root.showUnfinished()
            },
            onLock = {
                onClose()
                vm.lock()
            },
            onForget = { forgetting = true },
            onClose = onClose,
        ),
    )
}
