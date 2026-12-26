use pos_engine::commands::service_settings::ServiceSettings;
use tauri::State;

use super::Managed;

/// The service settings, for any logged-in operator.
#[tauri::command(async)]
pub fn get_service_settings(state: State<'_, Managed>) -> Result<ServiceSettings, String> {
    pos_engine::commands::service_settings::do_get_service_settings(state.inner())
}

/// Store the service settings; managers only.
#[tauri::command(async)]
pub fn set_service_settings(
    state: State<'_, Managed>,
    input: ServiceSettings,
) -> Result<ServiceSettings, String> {
    pos_engine::commands::service_settings::do_set_service_settings(state.inner(), input)
}
