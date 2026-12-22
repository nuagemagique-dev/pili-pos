package dev.nuagemagique.pilipos.feature.settings.fdmtoken

import uniffi.pos_ffi.FdmTokenState

/** The shortest and the longest token the engine takes. */
internal const val FDM_TOKEN_MIN = 16
internal const val FDM_TOKEN_MAX = 256

/** What the manager can do in the FDM token panel. */
internal data class FdmTokenCallbacks(
    /** "Saisir le jeton": opens the keypad, always empty. */
    val onEnter: () -> Unit = {},
    val onConfirm: (token: String) -> Unit = {},
    val onCancel: () -> Unit = {},
)

/**
 * What the FDM token panel shows. [stored] says whether there is a token, since when and by whom (null until read); the
 * token itself is never here: it goes from the keypad to the engine, which does not give it back.
 */
internal data class FdmTokenUiState(
    val manager: Boolean = false,
    val stored: FdmTokenState? = null,
    val entering: Boolean = false,
    val busy: Boolean = false,
    val saved: Boolean = false,
    val error: String? = null,
)
