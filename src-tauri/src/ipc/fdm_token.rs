use pos_engine::commands::fdm_token::FdmTokenState;
use tauri::State;

use super::Managed;

/// Whether the FDM's token is there, since when and by whom; managers only. Never the token.
#[tauri::command(async)]
pub fn get_fdm_token_state(state: State<'_, Managed>) -> Result<FdmTokenState, String> {
    pos_engine::commands::fdm_token::do_get_fdm_token_state(state.inner())
}

/// Store the token the FDM asks for; managers only.
#[tauri::command(async)]
pub fn set_fdm_token(state: State<'_, Managed>, token: String) -> Result<FdmTokenState, String> {
    pos_engine::commands::fdm_token::do_set_fdm_token(state.inner(), &token)
}
