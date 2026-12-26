use pos_engine::commands::network_devices::NetworkDevice;
use tauri::State;

use super::Managed;

/// The FDM, printers, card terminal and scale with their addresses, and what the search found for
/// the lost ones. No login needed.
#[tauri::command(async)]
pub fn get_network_devices(state: State<'_, Managed>) -> Result<Vec<NetworkDevice>, String> {
    pos_engine::commands::network_devices::do_get_network_devices(state.inner())
}

/// Use the device found at `address` for `role`.
#[tauri::command]
pub async fn use_network_device(
    state: State<'_, Managed>,
    role: String,
    address: String,
) -> Result<Vec<NetworkDevice>, String> {
    pos_engine::commands::network_devices::do_use_network_device(state.inner(), role, address).await
}

/// Look for the lost devices again soon (within 30 s).
#[tauri::command(async)]
pub fn search_network_devices(state: State<'_, Managed>) -> Result<(), String> {
    pos_engine::commands::network_devices::do_search_network_devices(state.inner())
}
