use pos_engine::commands::open_day::OpenDay;
use tauri::State;

use super::Managed;

/// The open booking period before its Z, unsigned; managers only.
#[tauri::command(async)]
pub fn get_open_day(state: State<'_, Managed>) -> Result<OpenDay, String> {
    pos_engine::commands::open_day::do_get_open_day(state.inner())
}
