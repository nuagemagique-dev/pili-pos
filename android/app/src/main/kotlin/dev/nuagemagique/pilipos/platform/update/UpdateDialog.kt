package dev.nuagemagique.pilipos.platform.update

import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import dev.nuagemagique.pilipos.R
import dev.nuagemagique.pilipos.ui.components.ConfirmDialog
import dev.nuagemagique.pilipos.ui.components.TextKeypad
import dev.nuagemagique.pilipos.ui.components.TextKeypadSpec

/** The dialog open over the update screen. */
internal enum class UpdateDialog {
    NONE,

    /** "Clear everything and go on" asks for a confirmation. */
    CLEAR,

    /** The registry token is typed. */
    TOKEN,
}

/** Draws [dialog] over the screen; put it last in a `Box` that fills the screen. */
@Composable
internal fun UpdateDialogs(
    dialog: UpdateDialog,
    actions: UpdateActions,
    onClose: () -> Unit,
) {
    when (dialog) {
        UpdateDialog.NONE -> Unit
        UpdateDialog.CLEAR ->
            ConfirmDialog(
                title = stringResource(R.string.plat_update_clear_title),
                message = stringResource(R.string.plat_update_clear_message),
                confirmText = stringResource(R.string.plat_update_clear),
                cancelText = stringResource(R.string.plat_update_cancel),
                onConfirm = {
                    onClose()
                    actions.onClearOrders()
                },
                onCancel = onClose,
                destructive = true,
            )
        UpdateDialog.TOKEN ->
            TextKeypad(
                spec =
                    TextKeypadSpec(
                        tag = "update_token",
                        title = stringResource(R.string.plat_update_token_title),
                        maxLen = RegistryTokenStore.MAX_LENGTH,
                        symbols = listOf("_"),
                        caseToggle = true,
                        hint = stringResource(R.string.plat_update_token_hint),
                        valid = RegistryTokenStore::looksValid,
                        invalidText = stringResource(R.string.plat_update_token_invalid),
                    ),
                onConfirm = {
                    onClose()
                    actions.onToken(it)
                },
                onCancel = onClose,
            )
    }
}
