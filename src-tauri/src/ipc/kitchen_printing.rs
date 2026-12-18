use tauri::State;

use super::Managed;

/// Whether bar and kitchen slips are printed (on by default), for any logged-in operator.
#[tauri::command(async)]
pub fn get_kitchen_printing(state: State<'_, Managed>) -> Result<bool, String> {
    pos_engine::commands::kitchen_printing::do_get_kitchen_printing(state.inner())
}

/// Switch the kitchen printing on or off; managers only.
#[tauri::command(async)]
pub fn set_kitchen_printing(state: State<'_, Managed>, enabled: bool) -> Result<bool, String> {
    pos_engine::commands::kitchen_printing::do_set_kitchen_printing(state.inner(), enabled)
}
