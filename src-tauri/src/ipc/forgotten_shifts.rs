use pos_engine::commands::forgotten_shifts::ForgottenShift;
use pos_engine::commands::social::SocialResult;
use tauri::State;

use super::Managed;

/// The shift the person logged in forgot to end on an earlier day.
#[tauri::command(async)]
pub fn get_forgotten_shift(state: State<'_, Managed>) -> Result<Option<ForgottenShift>, String> {
    pos_engine::commands::forgotten_shifts::do_get_forgotten_shift(state.inner())
}

/// End that shift and start the one of today; `left_at` ("HH:MM") is kept
/// for the payroll, never signed.
#[tauri::command]
pub async fn close_forgotten_shift(
    state: State<'_, Managed>,
    left_at: String,
) -> Result<SocialResult, String> {
    pos_engine::commands::forgotten_shifts::do_close_forgotten_shift(state.inner(), left_at).await
}

/// The shifts that ran over the end of their day; managers only.
#[tauri::command(async)]
pub fn list_forgotten_shifts(state: State<'_, Managed>) -> Result<Vec<ForgottenShift>, String> {
    pos_engine::commands::forgotten_shifts::do_list_forgotten_shifts(state.inner())
}

/// A manager gives or corrects the hour of one of them.
#[tauri::command(async)]
pub fn set_shift_left_at(
    state: State<'_, Managed>,
    shift_id: i64,
    left_at: String,
) -> Result<Vec<ForgottenShift>, String> {
    pos_engine::commands::forgotten_shifts::do_set_shift_left_at(state.inner(), shift_id, &left_at)
}
