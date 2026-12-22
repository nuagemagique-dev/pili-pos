//! The FDM token facade (engine module `fdm_token`): two commands as async methods of
//! [`PosEngine`].
//!
//! Each method mirrors its Tauri wrapper (`src-tauri/src/ipc/fdm_token.rs`): the same parameter
//! names and the single engine call. Managers only; no method gives the token back.

use pos_engine::commands::fdm_token;

use crate::convert;
use crate::core::PosEngine;
use crate::error::PosError;
use crate::records::fdm_token::FdmTokenState;

#[uniffi::export]
impl PosEngine {
    /// Whether the FDM's token is there, since when and by whom.
    #[expect(
        clippy::redundant_closure,
        reason = "check_command_parity.py wants the engine call spelled out"
    )]
    pub async fn get_fdm_token_state(&self) -> Result<FdmTokenState, PosError> {
        let state = self
            .blocking(|st| fdm_token::do_get_fdm_token_state(st))
            .await?;
        convert::out(&state)
    }

    /// Store the token the FDM asks for; in force at the next request.
    pub async fn set_fdm_token(&self, token: String) -> Result<FdmTokenState, PosError> {
        let state = self
            .blocking(move |st| fdm_token::do_set_fdm_token(st, &token))
            .await?;
        convert::out(&state)
    }
}
