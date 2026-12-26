use pos_engine::commands::cash_position::CashPosition;
use tauri::State;

use super::Managed;

/// The last drawer count and what should be in the drawer now; managers only.
#[tauri::command(async)]
pub fn get_cash_position(state: State<'_, Managed>) -> Result<CashPosition, String> {
    pos_engine::commands::cash_position::do_get_cash_position(state.inner())
}
