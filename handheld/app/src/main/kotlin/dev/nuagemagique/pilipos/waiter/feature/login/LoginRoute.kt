package dev.nuagemagique.pilipos.waiter.feature.login

import android.view.WindowManager
import androidx.activity.compose.LocalActivity
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.hilt.navigation.compose.hiltViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.nuagemagique.pilipos.waiter.core.Phase
import dev.nuagemagique.pilipos.waiter.data.AppState
import dev.nuagemagique.pilipos.waiter.feature.shell.LanguageViewModel
import dev.nuagemagique.pilipos.waiter.i18n.LocalLanguage
import dev.nuagemagique.pilipos.waiter.ui.components.Shell

/** The people, then the PIN of one of them. */
@Composable
fun LoginRoute(
    shell: Shell,
    app: AppState,
    draftTables: List<String>,
) {
    val vm: LoginViewModel = hiltViewModel()
    val languages: LanguageViewModel = hiltViewModel()
    val login by vm.login.collectAsStateWithLifecycle()
    val pin = login.pin
    if (pin == null) {
        StaffScreen(
            shell = shell,
            till = (app.phase as? Phase.LoggedOut)?.tillName.orEmpty(),
            login = login,
            online = app.online,
            reason = app.lockReason,
            draftTables = draftTables,
            language = LocalLanguage.current,
            onLanguage = languages::choose,
            onChoose = vm::choose,
        )
    } else {
        SecretWindow()
        PinScreen(shell, pin, vm::key, vm::back)
    }
}

/** No screenshot and no preview in the list of recent apps while a PIN is typed. */
@Composable
private fun SecretWindow() {
    val window = LocalActivity.current?.window ?: return
    DisposableEffect(window) {
        window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        onDispose { window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE) }
    }
}
